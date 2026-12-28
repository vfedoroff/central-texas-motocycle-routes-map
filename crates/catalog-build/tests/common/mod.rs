use anyhow::Result;
use catalog_build::social::MapViewport;
use image::{Rgb, RgbImage};
use std::{fs, path::Path};

/// Seed deterministic map assets so build tests never depend on USGS or the network.
pub fn seed_map_cache(root: &Path) -> Result<()> {
    let dir = root.join(".cache/social-maps");
    fs::create_dir_all(&dir)?;
    let mut all_coords: Vec<Vec<[f64; 2]>> = Vec::new();
    for entry in fs::read_dir(root.join("content/geometry/routes"))? {
        let geometry: serde_json::Value = serde_json::from_slice(&fs::read(entry?.path())?)?;
        let coords: Vec<[f64; 2]> =
            serde_json::from_value(geometry["geometry"]["coordinates"].clone())?;
        let viewport = MapViewport::for_route(&coords)?;
        seed_viewport(&dir, &viewport)?;
        all_coords.push(coords);
    }
    let slices: Vec<&[[f64; 2]]> = all_coords.iter().map(|c| c.as_slice()).collect();
    let alerts_vp = catalog_build::social::alerts_viewport(&slices)?;
    seed_viewport(&dir, &alerts_vp)?;
    let zips_dir = root.join(".cache/census-zips");
    fs::create_dir_all(&zips_dir)?;
    fs::write(
        zips_dir.join(catalog_build::zips::CACHED_JSON_FILENAME),
        r#"{"78701":[-97.7426,30.2706],"78641":[-97.9137,30.5579]}"#,
    )?;
    fs::write(
        zips_dir.join(catalog_build::zips::CACHED_META_FILENAME),
        r#"{"dataset_year":"2023","fetched_on":"2026-01-01","source_url":"https://www2.census.gov/"}"#,
    )?;
    let fcc_dir = root.join(".cache/fcc-coverage");
    fs::create_dir_all(&fcc_dir)?;
    if let Ok(catalog) = catalog_model::load_catalog(root) {
        let fcc_name = catalog_build::fcc_zones::cache_filename_for_objects(&catalog.objects);
        fs::write(
            fcc_dir.join(fcc_name),
            r#"{"type":"FeatureCollection","metadata":{"fetched_on":"2026-01-01","source_edited_on":null,"resolution":7},"features":[]}"#,
        )?;
    }
    Ok(())
}

fn seed_viewport(dir: &Path, viewport: &MapViewport) -> Result<()> {
    let (png, json) = viewport.cache_paths(dir)?;
    let mut image = RgbImage::from_pixel(1200, 420, Rgb([230, 235, 225]));
    // Mock a road crossing the map; this is a test asset, never a production fallback.
    for x in 0..1200 {
        image.put_pixel(x, 210, Rgb([255, 255, 255]));
    }
    fs::write(png.with_extension("gnis-v1.json"), "[]")?;
    image.save(png)?;
    fs::write(json, serde_json::to_vec(viewport)?)?;
    Ok(())
}
