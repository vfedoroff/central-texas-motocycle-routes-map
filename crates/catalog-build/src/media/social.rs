//! Social previews use the public-domain USGS National Map, without credentials.
//! Source and terms:
//! https://basemap.nationalmap.gov/arcgis/rest/services/USGSTopo/MapServer
//! https://www.usgs.gov/faqs/what-are-terms-uselicensing-map-services-and-data-national-map
//! Export protocol: https://developers.arcgis.com/rest/services-reference/enterprise/export-map/
//! Background PNGs and returned EPSG:3857 extents persist in `.cache/social-maps`.
//! Preserve that directory between CI builds; remove it to refresh USGS data.
//! Title/color changes reuse backgrounds; geographic changes get a new cache identity.

use anyhow::{Context, Result, bail};
use image::{Rgb, RgbImage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::OnceLock;
use std::{fs, thread, time::Duration};

pub const DEFAULT_ALERTS_VIEWPORT_POINTS: &[[f64; 2]] = &[[-100.1, 29.4], [-97.5, 31.1]];

fn parse_hex_color(color: &str, fallback: Rgb<u8>) -> Rgb<u8> {
    let hex = color.strip_prefix('#').unwrap_or(color);
    if hex.len() == 6 {
        Rgb([
            u8::from_str_radix(&hex[0..2], 16).unwrap_or(fallback[0]),
            u8::from_str_radix(&hex[2..4], 16).unwrap_or(fallback[1]),
            u8::from_str_radix(&hex[4..6], 16).unwrap_or(fallback[2]),
        ])
    } else {
        fallback
    }
}

/// Compute the combined map viewport covering all routes (or Central Texas defaults).
pub fn alerts_viewport(route_coords: &[&[[f64; 2]]]) -> Result<MapViewport> {
    let mut min_lon = f64::INFINITY;
    let mut min_lat = f64::INFINITY;
    let mut max_lon = f64::NEG_INFINITY;
    let mut max_lat = f64::NEG_INFINITY;
    let mut count = 0usize;

    for coords in route_coords {
        for &[lon, lat] in *coords {
            if !lon.is_finite() || !lat.is_finite() {
                continue;
            }
            min_lon = min_lon.min(lon);
            min_lat = min_lat.min(lat);
            max_lon = max_lon.max(lon);
            max_lat = max_lat.max(lat);
            count += 1;
        }
    }

    if count == 0 {
        MapViewport::for_route(DEFAULT_ALERTS_VIEWPORT_POINTS)
    } else {
        MapViewport::for_route(&[[min_lon, min_lat], [max_lon, max_lat]])
    }
}

/// Compute the map viewport tightly fitted to active alert pins (padded to at least 0.6° span).
pub fn alerts_viewport_for_pins(alert_pins: &[([f64; 2], bool)]) -> Result<MapViewport> {
    let mut min_lon = f64::INFINITY;
    let mut min_lat = f64::INFINITY;
    let mut max_lon = f64::NEG_INFINITY;
    let mut max_lat = f64::NEG_INFINITY;
    let mut count = 0usize;

    for &([lon, lat], _) in alert_pins {
        if !lon.is_finite() || !lat.is_finite() {
            continue;
        }
        min_lon = min_lon.min(lon);
        min_lat = min_lat.min(lat);
        max_lon = max_lon.max(lon);
        max_lat = max_lat.max(lat);
        count += 1;
    }

    if count == 0 {
        return MapViewport::for_route(DEFAULT_ALERTS_VIEWPORT_POINTS);
    }

    let cx = (min_lon + max_lon) / 2.0;
    let cy = (min_lat + max_lat) / 2.0;
    let half_lon = ((max_lon - min_lon) / 2.0).max(0.35) + 0.12;
    let half_lat = ((max_lat - min_lat) / 2.0).max(0.25) + 0.10;
    MapViewport::for_route(&[
        [cx - half_lon, cy - half_lat],
        [cx + half_lon, cy + half_lat],
    ])
}

fn fill_triangle(image: &mut RgbImage, p0: [f64; 2], p1: [f64; 2], p2: [f64; 2], color: Rgb<u8>) {
    let min_x = p0[0].min(p1[0]).min(p2[0]).floor().max(0.0) as u32;
    let max_x = p0[0]
        .max(p1[0])
        .max(p2[0])
        .ceil()
        .min(f64::from(image.width() - 1)) as u32;
    let min_y = p0[1].min(p1[1]).min(p2[1]).floor().max(0.0) as u32;
    let max_y = p0[1]
        .max(p1[1])
        .max(p2[1])
        .ceil()
        .min(f64::from(image.height() - 1)) as u32;

    let edge = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| -> f64 {
        (c[0] - a[0]) * (b[1] - a[1]) - (c[1] - a[1]) * (b[0] - a[0])
    };
    let area = edge(p0, p1, p2);
    if area.abs() < 1e-6 {
        return;
    }

    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let p = [f64::from(x) + 0.5, f64::from(y) + 0.5];
            let w0 = edge(p1, p2, p);
            let w1 = edge(p2, p0, p);
            let w2 = edge(p0, p1, p);
            if (area > 0.0 && w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0)
                || (area < 0.0 && w0 <= 0.0 && w1 <= 0.0 && w2 <= 0.0)
            {
                image.put_pixel(x, y, color);
            }
        }
    }
}

fn draw_warning_triangle(image: &mut RgbImage, cx: f64, cy: f64, size: f64, fill: Rgb<u8>) {
    let outer = size + 4.0;
    fill_triangle(
        image,
        [cx, cy - outer * 0.95],
        [cx - outer, cy + outer * 0.70],
        [cx + outer, cy + outer * 0.70],
        Rgb([255, 255, 255]),
    );
    fill_triangle(
        image,
        [cx, cy - size * 0.95],
        [cx - size, cy + size * 0.70],
        [cx + size, cy + size * 0.70],
        fill,
    );
    let glyph_color = Rgb([26, 26, 26]);
    let stroke_r = (size * 0.11).max(2.0);
    stroke(
        image,
        [cx, cy - size * 0.35],
        [cx, cy + size * 0.12],
        stroke_r,
        glyph_color,
    );
    stroke(
        image,
        [cx, cy + size * 0.38],
        [cx, cy + size * 0.38],
        stroke_r,
        glyph_color,
    );
}

/// Bump this constant whenever rendered preview layout, fonts, or styling changes
/// so `.cache/social-renders/` invalidates stale images automatically.
pub const RENDERER_VERSION: u32 = 4;

const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";
const JPEG_MAGIC: &[u8] = b"\xFF\xD8";

pub fn render_cache_key_route(
    coords: &[[f64; 2]],
    color: &str,
    title: &str,
    distance: f64,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(RENDERER_VERSION.to_le_bytes());
    hasher.update(b"\0route\0");
    hash_str(&mut hasher, color.strip_prefix('#').unwrap_or(color));
    hash_str(&mut hasher, title);
    hasher.update(distance.to_bits().to_le_bytes());
    hasher.update((coords.len() as u64).to_le_bytes());
    for &[lon, lat] in coords {
        hasher.update(lon.to_bits().to_le_bytes());
        hasher.update(lat.to_bits().to_le_bytes());
    }
    hex_encode(&hasher.finalize())
}

pub fn render_cache_key_alerts(
    routes: &[(&[[f64; 2]], &str)],
    alert_pins: &[([f64; 2], bool)],
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(RENDERER_VERSION.to_le_bytes());
    hasher.update(b"\0alerts\0");
    hasher.update((routes.len() as u64).to_le_bytes());
    for &(coords, color) in routes {
        hash_str(&mut hasher, color.strip_prefix('#').unwrap_or(color));
        hasher.update((coords.len() as u64).to_le_bytes());
        for &[lon, lat] in coords {
            hasher.update(lon.to_bits().to_le_bytes());
            hasher.update(lat.to_bits().to_le_bytes());
        }
    }
    hasher.update((alert_pins.len() as u64).to_le_bytes());
    for &([lon, lat], is_closure) in alert_pins {
        hasher.update(lon.to_bits().to_le_bytes());
        hasher.update(lat.to_bits().to_le_bytes());
        hasher.update([u8::from(is_closure)]);
    }
    hex_encode(&hasher.finalize())
}

fn hash_str(hasher: &mut Sha256, value: &str) {
    hasher.update((value.len() as u64).to_le_bytes());
    hasher.update(value.as_bytes());
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn render_cache_dir_for(map_cache_dir: &Path) -> std::path::PathBuf {
    map_cache_dir
        .parent()
        .unwrap_or(map_cache_dir)
        .join("social-renders")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderedPreview {
    pub jpg_filename: String,
    pub card_jpg_filename: String,
}

pub fn render_cache_key_overview(routes: &[(&[[f64; 2]], &str)]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(RENDERER_VERSION.to_le_bytes());
    hasher.update(b"\0overview\0");
    hasher.update((routes.len() as u64).to_le_bytes());
    for &(coords, color) in routes {
        hash_str(&mut hasher, color.strip_prefix('#').unwrap_or(color));
        hasher.update((coords.len() as u64).to_le_bytes());
        for &[lon, lat] in coords {
            hasher.update(lon.to_bits().to_le_bytes());
            hasher.update(lat.to_bits().to_le_bytes());
        }
    }
    hex_encode(&hasher.finalize())
}

pub fn render_cache_key_place(
    coord: [f64; 2],
    title: &str,
    category_label: &str,
    town: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(RENDERER_VERSION.to_le_bytes());
    hasher.update(b"\0place\0");
    hasher.update(coord[0].to_bits().to_le_bytes());
    hasher.update(coord[1].to_bits().to_le_bytes());
    hash_str(&mut hasher, title);
    hash_str(&mut hasher, category_label);
    hash_str(&mut hasher, town);
    hex_encode(&hasher.finalize())
}

/// Compute a 12-character lowercase hex SHA-256 fingerprint for asset cache busting.
pub fn fingerprint_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    hex_encode(&digest[..6])
}

fn preview_stem(png_path: &Path) -> Result<&str> {
    png_path
        .file_stem()
        .and_then(|s| s.to_str())
        .context("Preview image path must have a valid UTF-8 file stem")
}

fn has_valid_magic(path: &Path, magic: &[u8]) -> bool {
    use std::io::Read;
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut buf = vec![0u8; magic.len()];
    file.read_exact(&mut buf).is_ok() && buf == magic
}

fn render_or_reuse_cached<F>(
    render_cache_dir: &Path,
    cache_key: &str,
    png_path: &Path,
    render_fn: F,
) -> Result<RenderedPreview>
where
    F: FnOnce() -> Result<(RgbImage, RgbImage)>,
{
    let stem = preview_stem(png_path)?;
    let entry_dir = render_cache_dir.join(cache_key);
    let cached_png = entry_dir.join("full.png");
    let cached_jpg = entry_dir.join("full.jpg");
    let cached_card = entry_dir.join("card.jpg");

    if has_valid_magic(&cached_png, PNG_MAGIC)
        && has_valid_magic(&cached_jpg, JPEG_MAGIC)
        && has_valid_magic(&cached_card, JPEG_MAGIC)
    {
        let jpg_bytes = fs::read(&cached_jpg)?;
        let card_bytes = fs::read(&cached_card)?;
        let jpg_filename = format!("{stem}.{}.jpg", fingerprint_bytes(&jpg_bytes));
        let card_jpg_filename = format!("{stem}-card.{}.jpg", fingerprint_bytes(&card_bytes));
        fs::copy(&cached_png, png_path)?;
        fs::write(png_path.with_file_name(&jpg_filename), &jpg_bytes)?;
        fs::write(png_path.with_file_name(&card_jpg_filename), &card_bytes)?;
        return Ok(RenderedPreview {
            jpg_filename,
            card_jpg_filename,
        });
    }

    let (og_image, map_image) = render_fn()?;
    let (jpg_bytes, card_bytes) = save_preview_variants(&og_image, &map_image, png_path)?;
    let jpg_filename = format!("{stem}.{}.jpg", fingerprint_bytes(&jpg_bytes));
    let card_jpg_filename = format!("{stem}-card.{}.jpg", fingerprint_bytes(&card_bytes));
    fs::write(png_path.with_file_name(&jpg_filename), &jpg_bytes)?;
    fs::write(png_path.with_file_name(&card_jpg_filename), &card_bytes)?;

    fs::create_dir_all(&entry_dir)?;
    let tmp_png = entry_dir.join("full.png.tmp");
    let tmp_jpg = entry_dir.join("full.jpg.tmp");
    let tmp_card = entry_dir.join("card.jpg.tmp");
    fs::copy(png_path, &tmp_png)?;
    fs::write(&tmp_jpg, &jpg_bytes)?;
    fs::write(&tmp_card, &card_bytes)?;
    fs::rename(&tmp_png, &cached_png)?;
    fs::rename(&tmp_jpg, &cached_jpg)?;
    fs::rename(&tmp_card, &cached_card)?;
    Ok(RenderedPreview {
        jpg_filename,
        card_jpg_filename,
    })
}

fn fill_rect(image: &mut RgbImage, x0: u32, y0: u32, x1: u32, y1: u32, color: Rgb<u8>) {
    let x1 = x1.min(image.width());
    let y1 = y1.min(image.height());
    for y in y0..y1 {
        for x in x0..x1 {
            image.put_pixel(x, y, color);
        }
    }
}

fn blend_rect(
    image: &mut RgbImage,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    color: Rgb<u8>,
    alpha: f32,
) {
    let x1 = x1.min(image.width());
    let y1 = y1.min(image.height());
    for y in y0..y1 {
        for x in x0..x1 {
            let px = image.get_pixel_mut(x, y);
            for ch in 0..3 {
                px[ch] = (f32::from(px[ch]) * (1.0 - alpha) + f32::from(color[ch]) * alpha) as u8;
            }
        }
    }
}

fn draw_place_pin(image: &mut RgbImage, cx: f64, cy: f64, fill: Rgb<u8>) {
    stroke(image, [cx, cy], [cx, cy], 32.0, Rgb([255, 255, 255]));
    stroke(image, [cx, cy], [cx, cy], 22.0, fill);
    stroke(image, [cx, cy], [cx, cy], 8.0, Rgb([255, 255, 255]));
}

fn fit_font_size(font: &fontdue::Font, text: &str, max_size: f32, max_width: f32) -> f32 {
    let unit_width = text
        .chars()
        .map(|c| font.metrics(c, 1.0).advance_width)
        .sum::<f32>()
        .max(1.0);
    max_size.min(max_width / unit_width)
}

fn draw_og_overlay(base: &RgbImage, font: &fontdue::Font, title: &str, subtitle: &str) -> RgbImage {
    let mut og = base.clone();
    fill_rect(&mut og, 0, 0, 2400, 250, Rgb([248, 250, 252]));
    fill_rect(&mut og, 0, 248, 2400, 252, Rgb([226, 232, 240]));
    let title_size = fit_font_size(font, title, 92.0, 2120.0);
    draw_text(&mut og, font, title, 120, 145, title_size);
    draw_text_color(&mut og, font, subtitle, 120, 215, 42.0, Rgb([71, 85, 105]));
    blend_rect(&mut og, 0, 1185, 2400, 1260, Rgb([248, 250, 252]), 0.88);
    draw_text(&mut og, font, "RIDE ATLAS", 60, 1235, 30.0);
    draw_text(
        &mut og,
        font,
        "Map services and data available from U.S. Geological Survey, National Geospatial Program.",
        750,
        1235,
        26.0,
    );
    og
}

/// Render the 1200x630 Central Texas route overview map for the Home hero and OG card.
pub fn render_overview_image(
    routes: &[(&[[f64; 2]], &str)],
    path: &Path,
    cache_dir: &Path,
) -> Result<RenderedPreview> {
    let key = render_cache_key_overview(routes);
    let render_cache_dir = render_cache_dir_for(cache_dir);
    render_or_reuse_cached(&render_cache_dir, &key, path, || {
        let central_pts: Vec<[f64; 2]> = routes
            .iter()
            .flat_map(|(coords, _)| coords.iter().copied())
            .filter(|&[lon, lat]| (-100.5..=-96.5).contains(&lon) && (29.0..=31.8).contains(&lat))
            .collect();
        let requested = if central_pts.len() >= 2 {
            MapViewport::for_full_route(&central_pts)?
        } else {
            let all_pts: Vec<[f64; 2]> = routes
                .iter()
                .flat_map(|(coords, _)| coords.iter().copied())
                .collect();
            if all_pts.len() >= 2 {
                MapViewport::for_full_route(&all_pts)?
            } else {
                MapViewport::for_full_route(DEFAULT_ALERTS_VIEWPORT_POINTS)?
            }
        };
        let (background, viewport) =
            load_background_sized(&requested, cache_dir, FULL_EXPORT_WIDTH, FULL_EXPORT_HEIGHT)?;
        let mut map = image::imageops::resize(
            &background,
            MAP_WIDTH,
            FULL_MAP_HEIGHT,
            image::imageops::FilterType::Lanczos3,
        );
        for (coords, color) in routes {
            let route_color = parse_hex_color(color, Rgb([60, 80, 100]));
            let projected: Vec<_> = coords
                .iter()
                .map(|&p| viewport.pixel_in(p, f64::from(MAP_WIDTH), f64::from(FULL_MAP_HEIGHT)))
                .collect();
            for segment in projected.windows(2) {
                stroke(&mut map, segment[0], segment[1], 7.0, Rgb([255, 255, 255]));
            }
            for segment in projected.windows(2) {
                stroke(&mut map, segment[0], segment[1], 4.5, route_color);
            }
        }
        let font = fontdue::Font::from_bytes(
            include_bytes!("../../assets/fonts/Roboto.ttf") as &[u8],
            fontdue::FontSettings::default(),
        )
        .map_err(|e| anyhow::anyhow!(e))?;
        let subtitle = format!(
            "{} curated paved motorcycle routes · Central Texas",
            routes.len()
        );
        let og = draw_og_overlay(&map, &font, "Ride Atlas", &subtitle);
        Ok((og, map))
    })
}

/// Render a 1200x630 static map preview and branded OG card for an individual place.
pub fn render_place_image(
    coord: [f64; 2],
    title: &str,
    category_label: &str,
    town: &str,
    path: &Path,
    cache_dir: &Path,
) -> Result<RenderedPreview> {
    let key = render_cache_key_place(coord, title, category_label, town);
    let render_cache_dir = render_cache_dir_for(cache_dir);
    render_or_reuse_cached(&render_cache_dir, &key, path, || {
        let requested = MapViewport::for_place(coord)?;
        let (background, viewport) =
            load_background_sized(&requested, cache_dir, FULL_EXPORT_WIDTH, FULL_EXPORT_HEIGHT)?;
        let mut map = image::imageops::resize(
            &background,
            MAP_WIDTH,
            FULL_MAP_HEIGHT,
            image::imageops::FilterType::Lanczos3,
        );
        let [px, py] = viewport.pixel_in(coord, f64::from(MAP_WIDTH), f64::from(FULL_MAP_HEIGHT));
        draw_place_pin(&mut map, px, py, Rgb([220, 38, 38]));
        let font = fontdue::Font::from_bytes(
            include_bytes!("../../assets/fonts/Roboto.ttf") as &[u8],
            fontdue::FontSettings::default(),
        )
        .map_err(|e| anyhow::anyhow!(e))?;
        let subtitle = if town.is_empty() {
            format!("{category_label} · Texas")
        } else {
            format!("{category_label} · {town}")
        };
        let og = draw_og_overlay(&map, &font, title, &subtitle);
        Ok((og, map))
    })
}

/// Render the 1200x630 Road Alerts social preview over a cached USGS National Map export.
pub fn render_alerts_image(
    routes: &[(&[[f64; 2]], &str)],
    alert_pins: &[([f64; 2], bool)],
    path: &Path,
    cache_dir: &Path,
) -> Result<RenderedPreview> {
    let key = render_cache_key_alerts(routes, alert_pins);
    let render_cache_dir = render_cache_dir_for(cache_dir);
    render_or_reuse_cached(&render_cache_dir, &key, path, || {
        let mut image = RgbImage::from_pixel(2400, 1260, Rgb([246, 248, 245]));
        let requested = if !alert_pins.is_empty() {
            alerts_viewport_for_pins(alert_pins)?
        } else {
            let route_slices: Vec<&[[f64; 2]]> = routes.iter().map(|(c, _)| *c).collect();
            alerts_viewport(&route_slices)?
        };
        let (background, viewport) = load_background(&requested, cache_dir)?;
        let background = image::imageops::resize(
            &background,
            MAP_WIDTH,
            MAP_HEIGHT,
            image::imageops::FilterType::Lanczos3,
        );
        image::imageops::replace(&mut image, &background, 0, 340);

        for (coords, color) in routes {
            let route_color = parse_hex_color(color, Rgb([60, 80, 100]));
            let projected: Vec<_> = coords
                .iter()
                .map(|&p| {
                    let [x, y] = viewport.pixel(p);
                    [x, y + 340.0]
                })
                .collect();
            for segment in projected.windows(2) {
                stroke(
                    &mut image,
                    segment[0],
                    segment[1],
                    5.0,
                    Rgb([255, 255, 255]),
                );
            }
            for segment in projected.windows(2) {
                stroke(&mut image, segment[0], segment[1], 3.0, route_color);
            }
        }

        for &(coord, is_closure) in alert_pins {
            let [px, py_raw] = viewport.pixel(coord);
            let py = py_raw + 340.0;
            if (40.0..=2360.0).contains(&px) && (360.0..=1160.0).contains(&py) {
                let fill = if is_closure {
                    Rgb([192, 57, 43])
                } else {
                    Rgb([243, 156, 18])
                };
                draw_warning_triangle(&mut image, px, py, 24.0, fill);
            }
        }

        let font = fontdue::Font::from_bytes(
            include_bytes!("../../assets/fonts/Roboto.ttf") as &[u8],
            fontdue::FontSettings::default(),
        )
        .map_err(|e| anyhow::anyhow!(e))?;

        draw_warning_triangle(&mut image, 125.0, 175.0, 42.0, Rgb([243, 156, 18]));
        draw_text(
            &mut image,
            &font,
            "Central Texas Road Alerts",
            200,
            205,
            96.0,
        );
        draw_text_color(
            &mut image,
            &font,
            "Live TxDOT & County Closures · Hill Country",
            200,
            300,
            46.0,
            Rgb([146, 64, 14]),
        );
        draw_text(&mut image, &font, "RIDE ATLAS", 60, 1235, 30.0);
        draw_text(
            &mut image,
            &font,
            "Map services and data available from U.S. Geological Survey, National Geospatial Program.",
            750,
            1235,
            26.0,
        );
        let map_only = image.clone();
        Ok((image, map_only))
    })
}

/// Render a route: branded 1200x630 PNG for OG/social cards and clean map-only JPEGs for page/cards.
pub fn render_route_image(
    coords: &[[f64; 2]],
    color: &str,
    title: &str,
    distance: f64,
    path: &Path,
    cache_dir: &Path,
) -> Result<RenderedPreview> {
    let key = render_cache_key_route(coords, color, title, distance);
    let render_cache_dir = render_cache_dir_for(cache_dir);
    render_or_reuse_cached(&render_cache_dir, &key, path, || {
        let color = color.strip_prefix('#').unwrap_or(color);
        let route_color = parse_hex_color(color, Rgb([60, 80, 100]));
        let requested = MapViewport::for_full_route(coords)?;
        let (background, viewport) =
            load_background_sized(&requested, cache_dir, FULL_EXPORT_WIDTH, FULL_EXPORT_HEIGHT)?;
        let mut map = image::imageops::resize(
            &background,
            MAP_WIDTH,
            FULL_MAP_HEIGHT,
            image::imageops::FilterType::Lanczos3,
        );
        let projected: Vec<_> = coords
            .iter()
            .map(|&p| viewport.pixel_in(p, f64::from(MAP_WIDTH), f64::from(FULL_MAP_HEIGHT)))
            .collect();
        for segment in projected.windows(2) {
            stroke(&mut map, segment[0], segment[1], 13.0, Rgb([255, 255, 255]));
        }
        for segment in projected.windows(2) {
            stroke(&mut map, segment[0], segment[1], 7.0, route_color);
        }
        stroke(
            &mut map,
            projected[0],
            projected[0],
            27.0,
            Rgb([255, 255, 255]),
        );
        stroke(
            &mut map,
            projected[0],
            projected[0],
            18.0,
            Rgb([32, 46, 40]),
        );
        stroke(
            &mut map,
            projected[0],
            projected[0],
            7.0,
            Rgb([255, 255, 255]),
        );
        let font = fontdue::Font::from_bytes(
            include_bytes!("../../assets/fonts/Roboto.ttf") as &[u8],
            fontdue::FontSettings::default(),
        )
        .map_err(|e| anyhow::anyhow!(e))?;
        crate::social_places::draw_towns_in_panel(
            &mut map,
            &font,
            &viewport,
            coords,
            cache_dir,
            0.0,
            f64::from(FULL_MAP_HEIGHT),
            fetch_map_asset,
        )?;
        let og = draw_og_overlay(
            &map,
            &font,
            title,
            &format!("{distance:.1} miles · Central Texas"),
        );
        Ok((og, map))
    })
}

/// Save branded 1200x630 PNG (for Open Graph) and clean map-only 1200x630 and 640x336 JPEG bytes.
fn save_preview_variants(
    og_image: &RgbImage,
    map_image: &RgbImage,
    png_path: &Path,
) -> Result<(Vec<u8>, Vec<u8>)> {
    let full_og =
        image::imageops::resize(og_image, 1200, 630, image::imageops::FilterType::Lanczos3);
    full_og.save(png_path)?;

    let full_map =
        image::imageops::resize(map_image, 1200, 630, image::imageops::FilterType::Lanczos3);
    let jpg_bytes = encode_jpeg(&full_map, 82)?;
    let card = image::imageops::resize(map_image, 640, 336, image::imageops::FilterType::Lanczos3);
    let card_bytes = encode_jpeg(&card, 68)?;
    Ok((jpg_bytes, card_bytes))
}

fn encode_jpeg(image: &RgbImage, quality: u8) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality);
    encoder
        .encode(
            image.as_raw(),
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgb8,
        )
        .context("Failed to encode JPEG preview")?;
    Ok(bytes)
}

pub(crate) fn stroke(image: &mut RgbImage, a: [f64; 2], b: [f64; 2], radius: f64, color: Rgb<u8>) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let length_sq = dx * dx + dy * dy;
    let left = (a[0].min(b[0]) - radius).max(0.0) as u32;
    let right = (a[0].max(b[0]) + radius).min(f64::from(image.width() - 1)) as u32;
    let top = (a[1].min(b[1]) - radius).max(0.0) as u32;
    let bottom = (a[1].max(b[1]) + radius).min(f64::from(image.height() - 1)) as u32;
    for y in top..=bottom {
        for x in left..=right {
            let px = f64::from(x) - a[0];
            let py = f64::from(y) - a[1];
            let t = if length_sq == 0.0 {
                0.0
            } else {
                ((px * dx + py * dy) / length_sq).clamp(0.0, 1.0)
            };
            if (px - t * dx).powi(2) + (py - t * dy).powi(2) <= radius * radius {
                image.put_pixel(x, y, color);
            }
        }
    }
}

fn draw_text(
    image: &mut RgbImage,
    font: &fontdue::Font,
    text: &str,
    x: i32,
    baseline: i32,
    size: f32,
) {
    draw_text_color(image, font, text, x, baseline, size, Rgb([32, 46, 40]));
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_text_color(
    image: &mut RgbImage,
    font: &fontdue::Font,
    text: &str,
    x: i32,
    baseline: i32,
    size: f32,
    color: Rgb<u8>,
) {
    let mut cursor = x as f32;
    for c in text.chars() {
        let (m, bitmap) = font.rasterize(c, size);
        for y in 0..m.height {
            for x in 0..m.width {
                let px = cursor as i32 + m.xmin + x as i32;
                let py = baseline - m.ymin - m.height as i32 + y as i32;
                if px >= 0 && py >= 0 && px < image.width() as i32 && py < image.height() as i32 {
                    let alpha = bitmap[y * m.width + x] as f32 / 255.0;
                    let pixel = image.get_pixel_mut(px as u32, py as u32);
                    for channel in 0..3 {
                        pixel[channel] = (pixel[channel] as f32 * (1.0 - alpha)
                            + f32::from(color[channel]) * alpha)
                            as u8;
                    }
                }
            }
        }
        cursor += m.advance_width;
    }
}

const MAP_WIDTH: u32 = 2400;
const MAP_HEIGHT: u32 = 840;
const FULL_MAP_HEIGHT: u32 = 1260;
// Request at final display resolution: cached USGS cartography ignores DPI scaling,
// so a double-sized export would shrink its labels when the preview is downsampled.
const EXPORT_WIDTH: u32 = 1200;
const EXPORT_HEIGHT: u32 = 420;
const FULL_EXPORT_WIDTH: u32 = 1200;
const FULL_EXPORT_HEIGHT: u32 = 630;
const MAP_SERVICE: &str =
    "https://basemap.nationalmap.gov/arcgis/rest/services/USGSTopo/MapServer/export";

/// Web Mercator extent of a map export. Pixel coordinates are relative to the map panel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapViewport {
    pub xmin: f64,
    pub ymin: f64,
    pub xmax: f64,
    pub ymax: f64,
}

impl MapViewport {
    pub fn project([lon, lat]: [f64; 2]) -> [f64; 2] {
        let radius = 6_378_137.0;
        [
            radius * lon.to_radians(),
            radius
                * (std::f64::consts::FRAC_PI_4 + lat.to_radians() / 2.0)
                    .tan()
                    .ln(),
        ]
    }

    pub fn for_route(coords: &[[f64; 2]]) -> Result<Self> {
        if coords.is_empty()
            || coords.iter().any(|p| {
                !p[0].is_finite() || !p[1].is_finite() || p[0].abs() > 180.0 || p[1].abs() > 85.0
            })
        {
            bail!("Cannot generate a geographic preview: empty or invalid route coordinates");
        }
        let points: Vec<_> = coords.iter().copied().map(Self::project).collect();
        let min_x = points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        let max_x = points
            .iter()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max);
        let min_y = points.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        let max_y = points
            .iter()
            .map(|p| p[1])
            .fold(f64::NEG_INFINITY, f64::max);
        // Reserve map margins without distorting its aspect ratio; degenerate routes still get context.
        let meters_per_pixel = ((max_x - min_x) / 2160.0)
            .max((max_y - min_y) / 600.0)
            .max(2.0);
        let cx = (min_x + max_x) / 2.0;
        let cy = (min_y + max_y) / 2.0;
        Ok(Self {
            xmin: cx - 1200.0 * meters_per_pixel,
            xmax: cx + 1200.0 * meters_per_pixel,
            ymin: cy - 420.0 * meters_per_pixel,
            ymax: cy + 420.0 * meters_per_pixel,
        })
    }

    pub fn for_full_route(coords: &[[f64; 2]]) -> Result<Self> {
        if coords.is_empty()
            || coords.iter().any(|p| {
                !p[0].is_finite() || !p[1].is_finite() || p[0].abs() > 180.0 || p[1].abs() > 85.0
            })
        {
            bail!("Cannot generate a geographic preview: empty or invalid route coordinates");
        }
        let points: Vec<_> = coords.iter().copied().map(Self::project).collect();
        let min_x = points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        let max_x = points
            .iter()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max);
        let min_y = points.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        let max_y = points
            .iter()
            .map(|p| p[1])
            .fold(f64::NEG_INFINITY, f64::max);
        // Reserve generous margins (especially top for OG overlay crop safety) at 1200x630 aspect.
        let meters_per_pixel = ((max_x - min_x) / 2000.0)
            .max((max_y - min_y) / 760.0)
            .max(2.0);
        let cx = (min_x + max_x) / 2.0;
        let cy = (min_y + max_y) / 2.0;
        Ok(Self {
            xmin: cx - 1200.0 * meters_per_pixel,
            xmax: cx + 1200.0 * meters_per_pixel,
            ymin: cy - 630.0 * meters_per_pixel,
            ymax: cy + 630.0 * meters_per_pixel,
        })
    }

    pub fn for_place(coord: [f64; 2]) -> Result<Self> {
        let [lon, lat] = coord;
        if !lon.is_finite() || !lat.is_finite() || lon.abs() > 180.0 || lat.abs() > 85.0 {
            bail!("Cannot generate a geographic preview: invalid place coordinates");
        }
        let [cx, cy] = Self::project(coord);
        // ~10 km half-width, ~5.25 km half-height so nearby roads and towns give clear context.
        let half_w = 10_000.0;
        let half_h = half_w * (630.0 / 1200.0);
        Ok(Self {
            xmin: cx - half_w,
            xmax: cx + half_w,
            ymin: cy - half_h,
            ymax: cy + half_h,
        })
    }

    pub fn pixel(&self, coord: [f64; 2]) -> [f64; 2] {
        self.pixel_in(coord, f64::from(MAP_WIDTH), f64::from(MAP_HEIGHT))
    }

    pub fn pixel_in(&self, coord: [f64; 2], width: f64, height: f64) -> [f64; 2] {
        let [x, y] = Self::project(coord);
        [
            (x - self.xmin) / (self.xmax - self.xmin) * width,
            (self.ymax - y) / (self.ymax - self.ymin) * height,
        ]
    }

    fn request_url_sized(&self, width: u32, height: u32) -> Result<url::Url> {
        let mut url = url::Url::parse(MAP_SERVICE)?;
        url.query_pairs_mut().extend_pairs([
            (
                "bbox",
                format!("{},{},{},{}", self.xmin, self.ymin, self.xmax, self.ymax),
            ),
            ("bboxSR", "3857".into()),
            ("imageSR", "3857".into()),
            ("size", format!("{width},{height}")),
            ("dpi", "96".into()),
            ("format", "png24".into()),
            ("transparent", "false".into()),
            ("f", "json".into()),
        ]);
        Ok(url)
    }

    /// Cache identity includes the source, projection, extent, dimensions and label density.
    pub fn cache_paths(&self, dir: &Path) -> Result<(std::path::PathBuf, std::path::PathBuf)> {
        self.cache_paths_sized(dir, EXPORT_WIDTH, EXPORT_HEIGHT)
    }

    pub fn cache_paths_sized(
        &self,
        dir: &Path,
        width: u32,
        height: u32,
    ) -> Result<(std::path::PathBuf, std::path::PathBuf)> {
        let key: String =
            Sha256::digest(self.request_url_sized(width, height)?.as_str().as_bytes())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
        Ok((
            dir.join(format!("{key}.png")),
            dir.join(format!("{key}.json")),
        ))
    }
}

#[derive(Deserialize)]
struct MapExport {
    href: String,
    width: u32,
    height: u32,
    extent: MapViewport,
}

#[cfg(test)]
fn validate_background(bytes: &[u8], viewport: &MapViewport) -> Result<RgbImage> {
    validate_background_sized(bytes, viewport, EXPORT_WIDTH, EXPORT_HEIGHT)
}

fn validate_background_sized(
    bytes: &[u8],
    viewport: &MapViewport,
    expected_w: u32,
    expected_h: u32,
) -> Result<RgbImage> {
    if ![viewport.xmin, viewport.xmax, viewport.ymin, viewport.ymax]
        .iter()
        .all(|v| v.is_finite())
        || viewport.xmin >= viewport.xmax
        || viewport.ymin >= viewport.ymax
    {
        bail!("USGS map has an invalid extent");
    }
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)?.into_rgb8();
    if image.dimensions() != (expected_w, expected_h) {
        bail!(
            "USGS map has unexpected dimensions {:?}",
            image.dimensions()
        );
    }
    // A blank service response must never masquerade as a map.
    if image.pixels().all(|p| p == image.get_pixel(0, 0)) {
        bail!("USGS returned a blank map image");
    }
    Ok(image)
}

fn map_http_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .into()
    })
}

fn is_retryable_ureq_error(err: &ureq::Error) -> bool {
    match err {
        ureq::Error::StatusCode(code) => *code == 429 || (500..=599).contains(code),
        ureq::Error::Timeout(_)
        | ureq::Error::Io(_)
        | ureq::Error::ConnectionFailed
        | ureq::Error::HostNotFound => true,
        _ => false,
    }
}

fn retry_transient<T, E>(
    max_attempts: usize,
    base_delay: Duration,
    mut op: impl FnMut() -> std::result::Result<T, E>,
    is_retryable: impl Fn(&E) -> bool,
    mut on_retry: impl FnMut(usize, &E, Duration),
) -> std::result::Result<T, E> {
    let mut attempt = 1usize;
    loop {
        match op() {
            Ok(value) => return Ok(value),
            Err(err) if attempt < max_attempts && is_retryable(&err) => {
                let delay = base_delay * (1_u32 << (attempt - 1));
                on_retry(attempt, &err, delay);
                if !delay.is_zero() {
                    thread::sleep(delay);
                }
                attempt += 1;
            }
            Err(err) => return Err(err),
        }
    }
}

fn fetch_map_asset(url: &str) -> Result<Vec<u8>> {
    let agent = map_http_agent();
    retry_transient(
        5,
        Duration::from_secs(1),
        || {
            agent
                .get(url)
                .header("User-Agent", "RideAtlas/1.0 (static route previews)")
                .call()?
                .body_mut()
                .with_config()
                .limit(16 * 1024 * 1024)
                .read_to_vec()
        },
        is_retryable_ureq_error,
        |attempt, err, delay| {
            eprintln!(
                "Transient USGS fetch error (attempt {attempt}/5): {err}; retrying in {}s",
                delay.as_secs()
            );
        },
    )
    .map_err(Into::into)
}

fn load_background(viewport: &MapViewport, dir: &Path) -> Result<(RgbImage, MapViewport)> {
    load_background_sized(viewport, dir, EXPORT_WIDTH, EXPORT_HEIGHT)
}

fn load_background_sized(
    viewport: &MapViewport,
    dir: &Path,
    width: u32,
    height: u32,
) -> Result<(RgbImage, MapViewport)> {
    load_background_with_sized(viewport, dir, width, height, fetch_map_asset).with_context(|| format!(
        "USGS geographic preview unavailable (cache: {}). Check network access or restore the map cache; no outline fallback was generated", dir.display()))
}

#[cfg(test)]
fn load_background_with(
    viewport: &MapViewport,
    dir: &Path,
    fetch: impl FnMut(&str) -> Result<Vec<u8>>,
) -> Result<(RgbImage, MapViewport)> {
    load_background_with_sized(viewport, dir, EXPORT_WIDTH, EXPORT_HEIGHT, fetch)
}

fn load_background_with_sized(
    viewport: &MapViewport,
    dir: &Path,
    width: u32,
    height: u32,
    mut fetch: impl FnMut(&str) -> Result<Vec<u8>>,
) -> Result<(RgbImage, MapViewport)> {
    let (image_path, extent_path) = viewport.cache_paths_sized(dir, width, height)?;
    if image_path.exists() && extent_path.exists() {
        let cached = (|| -> Result<_> {
            let extent: MapViewport = serde_json::from_slice(&fs::read(&extent_path)?)?;
            let image = validate_background_sized(&fs::read(&image_path)?, &extent, width, height)?;
            Ok((image, extent))
        })();
        if let Ok(background) = cached {
            return Ok(background);
        }
        eprintln!(
            "Invalid USGS preview cache {}; fetching a fresh export",
            image_path.display()
        );
    }
    eprintln!("Fetching USGS preview map for {}", image_path.display());
    let response = fetch(viewport.request_url_sized(width, height)?.as_str())?;
    let export: MapExport = serde_json::from_slice(&response).with_context(|| {
        format!(
            "Invalid USGS export response: {}",
            String::from_utf8_lossy(&response[..response.len().min(500)])
        )
    })?;
    if (export.width, export.height) != (width, height) {
        bail!("USGS export dimensions do not match the request");
    }
    let href = url::Url::parse(&export.href)?;
    if href.scheme() != "https" || href.host_str() != Some("basemap.nationalmap.gov") {
        bail!("USGS export returned an unexpected image host");
    }
    let bytes = fetch(href.as_str())?;
    let image = validate_background_sized(&bytes, &export.extent, width, height)?;
    fs::create_dir_all(dir)?;
    // Publish the manifest last so interrupted downloads are never valid cache entries.
    let temp_image = image_path.with_extension("png.tmp");
    let temp_extent = extent_path.with_extension("json.tmp");
    fs::write(&temp_image, &bytes)?;
    fs::write(&temp_extent, serde_json::to_vec(&export.extent)?)?;
    fs::rename(temp_image, image_path)?;
    fs::rename(temp_extent, extent_path)?;
    Ok((image, export.extent))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn map_bytes() -> Vec<u8> {
        let mut image = RgbImage::from_pixel(EXPORT_WIDTH, EXPORT_HEIGHT, Rgb([230, 235, 225]));
        image.put_pixel(600, 210, Rgb([255, 255, 255]));
        let mut out = Cursor::new(Vec::new());
        image.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn cache_reuses_map_and_preserves_server_extent() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let requested = MapViewport::for_route(&[[-98.0, 30.0], [-97.0, 31.0]])?;
        let actual = MapViewport {
            xmin: requested.xmin - 100.0,
            ..requested.clone()
        };
        let response = serde_json::to_vec(&serde_json::json!({
            "href": "https://basemap.nationalmap.gov/test.png", "width": EXPORT_WIDTH,
            "height": EXPORT_HEIGHT, "extent": actual,
        }))?;
        let mut calls = 0;
        let (_, extent) = load_background_with(&requested, dir.path(), |_| {
            calls += 1;
            Ok(if calls == 1 {
                response.clone()
            } else {
                map_bytes()
            })
        })?;
        assert_eq!(calls, 2);
        assert_eq!(extent.xmin, actual.xmin);
        let (_, cached_extent) = load_background_with(&requested, dir.path(), |_| {
            panic!("warm cache must work without network")
        })?;
        assert_eq!(cached_extent.xmin, actual.xmin);
        Ok(())
    }

    #[test]
    fn failed_fetch_never_creates_a_cache_entry() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let viewport = MapViewport::for_route(&[[-98.0, 30.0]])?;
        let result = load_background_with(&viewport, dir.path(), |_| bail!("offline"));
        assert!(result.unwrap_err().to_string().contains("offline"));
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn corrupted_cache_is_refetched_and_error_responses_are_rejected() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let viewport = MapViewport::for_route(&[[-98.0, 30.0]])?;
        let (png, json) = viewport.cache_paths(dir.path())?;
        fs::write(png, b"incomplete image")?;
        fs::write(json, serde_json::to_vec(&viewport)?)?;
        let result = load_background_with(&viewport, dir.path(), |_| {
            Ok(br#"{"error":{"code":500}}"#.to_vec())
        });
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("Invalid USGS export response")
        );
        Ok(())
    }

    #[test]
    fn blank_maps_and_invalid_extents_are_rejected() -> Result<()> {
        let extent = MapViewport::for_route(&[[-98.0, 30.0]])?;
        let image = RgbImage::from_pixel(EXPORT_WIDTH, EXPORT_HEIGHT, Rgb([255, 255, 255]));
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png)?;
        assert!(
            validate_background(&bytes.into_inner(), &extent)
                .unwrap_err()
                .to_string()
                .contains("blank")
        );
        let invalid = MapViewport {
            xmax: extent.xmin,
            ..extent
        };
        assert!(
            validate_background(&map_bytes(), &invalid)
                .unwrap_err()
                .to_string()
                .contains("extent")
        );
        Ok(())
    }

    #[test]
    fn cache_identity_tracks_geography() -> Result<()> {
        let a = MapViewport::for_route(&[[-98.0, 30.0]])?;
        let b = MapViewport::for_route(&[[-99.0, 30.0]])?;
        assert_ne!(
            a.cache_paths(Path::new("cache"))?,
            b.cache_paths(Path::new("cache"))?
        );
        Ok(())
    }

    #[test]
    fn fingerprint_bytes_is_deterministic_and_sensitive() {
        let a = fingerprint_bytes(b"hello");
        let b = fingerprint_bytes(b"hello");
        let c = fingerprint_bytes(b"hellp");
        assert_eq!(a.len(), 12);
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn rendered_cache_reuses_all_three_variants_on_hit() -> Result<()> {
        let cache = tempfile::tempdir()?;
        let out = tempfile::tempdir()?;
        let png_path = out.path().join("route.png");
        let coords = [[-98.0, 30.0], [-97.8, 30.2]];
        let key = render_cache_key_route(&coords, "#ff0000", "Test Loop", 25.0);

        let mut renders = 0;
        let first = render_or_reuse_cached(cache.path(), &key, &png_path, || {
            renders += 1;
            let img = RgbImage::from_pixel(120, 63, Rgb([100, 120, 140]));
            Ok((img.clone(), img))
        })?;
        assert_eq!(renders, 1);

        let out2 = tempfile::tempdir()?;
        let png_path2 = out2.path().join("route.png");
        let second = render_or_reuse_cached(cache.path(), &key, &png_path2, || {
            renders += 1;
            panic!("warm render cache must skip rendering")
        })?;
        assert_eq!(renders, 1);
        assert_eq!(first, second);
        assert!(png_path2.exists());
        assert!(out2.path().join(&second.jpg_filename).exists());
        assert!(out2.path().join(&second.card_jpg_filename).exists());
        Ok(())
    }

    #[test]
    fn rendered_cache_invalidates_on_title_color_or_distance_change() {
        let coords = [[-98.0, 30.0], [-97.8, 30.2]];
        let base = render_cache_key_route(&coords, "#ff0000", "Test Loop", 25.0);
        let diff_title = render_cache_key_route(&coords, "#ff0000", "Other Loop", 25.0);
        let diff_color = render_cache_key_route(&coords, "#00ff00", "Test Loop", 25.0);
        let diff_dist = render_cache_key_route(&coords, "#ff0000", "Test Loop", 25.5);
        assert_ne!(base, diff_title);
        assert_ne!(base, diff_color);
        assert_ne!(base, diff_dist);
    }

    #[test]
    fn rendered_cache_recovers_from_corrupt_entry() -> Result<()> {
        let cache = tempfile::tempdir()?;
        let out = tempfile::tempdir()?;
        let png_path = out.path().join("route.png");
        let coords = [[-98.0, 30.0], [-97.8, 30.2]];
        let key = render_cache_key_route(&coords, "#ff0000", "Test Loop", 25.0);
        let entry = cache.path().join(&key);
        fs::create_dir_all(&entry)?;
        fs::write(entry.join("full.png"), b"not-a-png")?;
        fs::write(entry.join("full.jpg"), b"\xFF\xD8ok")?;
        fs::write(entry.join("card.jpg"), b"\xFF\xD8ok")?;

        let mut renders = 0;
        render_or_reuse_cached(cache.path(), &key, &png_path, || {
            renders += 1;
            let img = RgbImage::from_pixel(120, 63, Rgb([200, 180, 160]));
            Ok((img.clone(), img))
        })?;
        assert_eq!(renders, 1);
        assert!(has_valid_magic(&entry.join("full.png"), PNG_MAGIC));
        Ok(())
    }

    #[test]
    fn retry_transient_succeeds_after_transient_failures() {
        let mut attempts = 0usize;
        let mut retries = Vec::new();
        let result = retry_transient(
            5,
            Duration::ZERO,
            || {
                attempts += 1;
                if attempts < 3 {
                    Err(ureq::Error::StatusCode(502))
                } else {
                    Ok(b"ok".to_vec())
                }
            },
            is_retryable_ureq_error,
            |attempt, _, _| retries.push(attempt),
        );
        assert_eq!(result.unwrap(), b"ok");
        assert_eq!(attempts, 3);
        assert_eq!(retries, vec![1, 2]);
    }

    #[test]
    fn retry_transient_stops_immediately_on_non_retryable_error() {
        let mut attempts = 0usize;
        let result: std::result::Result<(), ureq::Error> = retry_transient(
            5,
            Duration::ZERO,
            || {
                attempts += 1;
                Err(ureq::Error::StatusCode(404))
            },
            is_retryable_ureq_error,
            |_, _, _| panic!("404 must not be retried"),
        );
        assert!(result.is_err());
        assert_eq!(attempts, 1);
    }

    #[test]
    fn is_retryable_ureq_error_matches_transient_statuses() {
        for code in [429, 500, 502, 503, 504] {
            assert!(
                is_retryable_ureq_error(&ureq::Error::StatusCode(code)),
                "expected {code} to be retryable"
            );
        }
        for code in [400, 403, 404] {
            assert!(
                !is_retryable_ureq_error(&ureq::Error::StatusCode(code)),
                "expected {code} not to be retryable"
            );
        }
    }
}
