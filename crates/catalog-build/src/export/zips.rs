//! Offline Texas ZIP centroid cache built from the public US Census ZCTA Gazetteer.
//! Source: https://www2.census.gov/geo/docs/maps-data/data/gazetteer/2023_Gazetteer/2023_Gaz_zcta_national.zip
//! Cached under `.cache/census-zips/` (gitignored, persisted in CI via `actions/cache`),
//! matching the `.cache/social-maps/` build-cache pattern.

use anyhow::{Context, Result, bail};
use flate2::read::DeflateDecoder;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

pub const CENSUS_ZCTA_YEAR: &str = "2023";
pub const CENSUS_ZCTA_URL: &str = "https://www2.census.gov/geo/docs/maps-data/data/gazetteer/2023_Gazetteer/2023_Gaz_zcta_national.zip";
pub const CACHED_ZIP_FILENAME: &str = "2023_Gaz_zcta_national.zip";
pub const CACHED_JSON_FILENAME: &str = "tx-zips-2023.json";
pub const CACHED_META_FILENAME: &str = "tx-zips-2023.meta.json";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TxZipsMetadata {
    pub dataset_year: String,
    pub fetched_on: String,
    pub source_url: String,
}

/// Read freshness metadata for the cached Census TX ZIP table.
/// Uses `tx-zips-2023.meta.json` when present, otherwise derives the date from
/// the cached JSON file's modification time.
pub fn read_tx_zips_metadata(cache_dir: &Path) -> TxZipsMetadata {
    let meta_path = cache_dir.join(CACHED_META_FILENAME);
    if let Ok(bytes) = fs::read(&meta_path)
        && let Ok(meta) = serde_json::from_slice::<TxZipsMetadata>(&bytes)
    {
        return meta;
    }
    let json_path = cache_dir.join(CACHED_JSON_FILENAME);
    let mtime_date = fs::metadata(&json_path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .and_then(|d| crate::fcc_zones::epoch_ms_to_iso_date((d.as_secs() as i64) * 1000));
    TxZipsMetadata {
        dataset_year: CENSUS_ZCTA_YEAR.to_string(),
        fetched_on: mtime_date.unwrap_or_else(|| CENSUS_ZCTA_YEAR.to_string()),
        source_url: CENSUS_ZCTA_URL.to_string(),
    }
}

/// Ensure `.cache/census-zips/tx-zips-2023.json` exists and return its path.
/// Reuses the cached JSON offline when present; otherwise downloads and parses
/// the public US Census ZCTA Gazetteer ZIP into the cache directory.
pub fn ensure_tx_zips_cache(cache_dir: &Path) -> Result<PathBuf> {
    fs::create_dir_all(cache_dir)?;
    let json_path = cache_dir.join(CACHED_JSON_FILENAME);
    if json_path.is_file() && json_path.metadata().map(|m| m.len() > 2).unwrap_or(false) {
        return Ok(json_path);
    }

    let zip_path = cache_dir.join(CACHED_ZIP_FILENAME);
    let zip_bytes =
        if zip_path.is_file() && zip_path.metadata().map(|m| m.len() > 0).unwrap_or(false) {
            fs::read(&zip_path).with_context(|| format!("Failed to read {}", zip_path.display()))?
        } else {
            let agent = ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(60)))
                .build()
                .new_agent();
            let mut resp = agent
                .get(CENSUS_ZCTA_URL)
                .header("User-Agent", "RideAtlas/0.1 (+https://ride.v79tx.com)")
                .call()
                .with_context(|| {
                    format!("Failed to download Census ZCTA data from {CENSUS_ZCTA_URL}")
                })?;
            let mut bytes = Vec::new();
            resp.body_mut()
                .as_reader()
                .read_to_end(&mut bytes)
                .context("Failed to read Census ZCTA ZIP response")?;
            let tmp_zip = cache_dir.join(format!("{CACHED_ZIP_FILENAME}.tmp"));
            fs::write(&tmp_zip, &bytes)?;
            fs::rename(&tmp_zip, &zip_path)?;
            bytes
        };

    let tsv = extract_first_txt_from_zip(&zip_bytes)?;
    let tx_zips = parse_texas_zips_tsv(&tsv)?;
    if tx_zips.is_empty() {
        bail!("Parsed 0 Texas ZIP entries from Census ZCTA gazetteer");
    }
    let encoded = serde_json::to_vec(&tx_zips)?;
    let tmp_json = cache_dir.join(format!("{CACHED_JSON_FILENAME}.tmp"));
    fs::write(&tmp_json, encoded)?;
    fs::rename(&tmp_json, &json_path)?;
    let meta = TxZipsMetadata {
        dataset_year: CENSUS_ZCTA_YEAR.to_string(),
        fetched_on: crate::scaffold::today_iso_date(),
        source_url: CENSUS_ZCTA_URL.to_string(),
    };
    let tmp_meta = cache_dir.join(format!("{CACHED_META_FILENAME}.tmp"));
    fs::write(&tmp_meta, serde_json::to_vec_pretty(&meta)?)?;
    fs::rename(&tmp_meta, cache_dir.join(CACHED_META_FILENAME))?;
    Ok(json_path)
}

fn is_texas_zip(z: &str) -> bool {
    if z.len() != 5 || !z.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    z.starts_with("733") || z.starts_with("885") || ("750"..="799").contains(&&z[..3])
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

pub fn parse_texas_zips_tsv(tsv: &str) -> Result<BTreeMap<String, [f64; 2]>> {
    let mut lines = tsv.lines();
    let header_line = lines.next().context("Empty Census ZCTA TSV")?;
    let headers: Vec<&str> = header_line.split('\t').map(str::trim).collect();
    let geoid_i = headers
        .iter()
        .position(|h| *h == "GEOID")
        .context("Missing GEOID column in Census ZCTA TSV")?;
    let lat_i = headers
        .iter()
        .position(|h| *h == "INTPTLAT")
        .context("Missing INTPTLAT column in Census ZCTA TSV")?;
    let lon_i = headers
        .iter()
        .position(|h| *h == "INTPTLONG")
        .context("Missing INTPTLONG column in Census ZCTA TSV")?;

    let min_cols = geoid_i.max(lat_i).max(lon_i) + 1;
    let mut out = BTreeMap::new();
    for line in lines {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < min_cols {
            continue;
        }
        let zip = cols[geoid_i].trim();
        if !is_texas_zip(zip) {
            continue;
        }
        let (Ok(lat), Ok(lon)) = (
            cols[lat_i].trim().parse::<f64>(),
            cols[lon_i].trim().parse::<f64>(),
        ) else {
            continue;
        };
        if lat.is_finite() && lon.is_finite() {
            out.insert(zip.to_string(), [round4(lon), round4(lat)]);
        }
    }
    Ok(out)
}

/// Extract the first `.txt` entry from a standard ZIP archive using stored (0) or deflate (8).
pub fn extract_first_txt_from_zip(zip_bytes: &[u8]) -> Result<String> {
    let mut offset = 0usize;
    while offset + 30 <= zip_bytes.len() {
        let sig = u32::from_le_bytes([
            zip_bytes[offset],
            zip_bytes[offset + 1],
            zip_bytes[offset + 2],
            zip_bytes[offset + 3],
        ]);
        if sig != 0x0403_4b50 {
            break;
        }
        let flags = u16::from_le_bytes([zip_bytes[offset + 6], zip_bytes[offset + 7]]);
        let method = u16::from_le_bytes([zip_bytes[offset + 8], zip_bytes[offset + 9]]);
        let mut comp_size = u32::from_le_bytes([
            zip_bytes[offset + 18],
            zip_bytes[offset + 19],
            zip_bytes[offset + 20],
            zip_bytes[offset + 21],
        ]) as usize;
        let name_len =
            u16::from_le_bytes([zip_bytes[offset + 26], zip_bytes[offset + 27]]) as usize;
        let extra_len =
            u16::from_le_bytes([zip_bytes[offset + 28], zip_bytes[offset + 29]]) as usize;
        let name_start = offset + 30;
        let name_end = name_start + name_len;
        let data_start = name_end + extra_len;
        if data_start > zip_bytes.len() {
            bail!("Truncated ZIP header in Census ZCTA archive");
        }
        let name = String::from_utf8_lossy(&zip_bytes[name_start..name_end]);

        // If data descriptor bit (bit 3) is set and compressed size is 0, look up the central directory.
        if (flags & 0x0008) != 0 && comp_size == 0 {
            comp_size = find_compressed_size_in_central_dir(zip_bytes, &name)?;
        }
        let data_end = data_start + comp_size;
        if data_end > zip_bytes.len() {
            bail!("Truncated ZIP entry payload for {name}");
        }
        if name.ends_with(".txt") {
            let slice = &zip_bytes[data_start..data_end];
            let mut text = String::new();
            match method {
                0 => text = String::from_utf8_lossy(slice).into_owned(),
                8 => {
                    let mut dec = DeflateDecoder::new(slice);
                    dec.read_to_string(&mut text)
                        .with_context(|| format!("Failed to deflate {name}"))?;
                }
                other => bail!("Unsupported ZIP compression method {other} for {name}"),
            }
            return Ok(text);
        }
        offset = data_end;
    }
    bail!("No .txt entry found in Census ZCTA ZIP archive")
}

fn find_compressed_size_in_central_dir(zip_bytes: &[u8], target: &str) -> Result<usize> {
    let mut i = 0usize;
    while i + 46 <= zip_bytes.len() {
        let sig = u32::from_le_bytes([
            zip_bytes[i],
            zip_bytes[i + 1],
            zip_bytes[i + 2],
            zip_bytes[i + 3],
        ]);
        if sig == 0x0201_4b50 {
            let comp_size = u32::from_le_bytes([
                zip_bytes[i + 20],
                zip_bytes[i + 21],
                zip_bytes[i + 22],
                zip_bytes[i + 23],
            ]) as usize;
            let name_len = u16::from_le_bytes([zip_bytes[i + 28], zip_bytes[i + 29]]) as usize;
            let extra_len = u16::from_le_bytes([zip_bytes[i + 30], zip_bytes[i + 31]]) as usize;
            let comment_len = u16::from_le_bytes([zip_bytes[i + 32], zip_bytes[i + 33]]) as usize;
            let name_start = i + 46;
            let name_end = name_start + name_len;
            if name_end <= zip_bytes.len() {
                let name = String::from_utf8_lossy(&zip_bytes[name_start..name_end]);
                if name == target {
                    return Ok(comp_size);
                }
            }
            i = name_end + extra_len + comment_len;
            continue;
        }
        i += 1;
    }
    bail!("Could not resolve compressed size for {target} in central directory")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_texas_zips_and_filters_other_states() {
        let tsv = "GEOID\tALAND\tINTPTLAT\tINTPTLONG   \n\
                   78701\t100\t30.27061\t-97.74262\n\
                   10001\t100\t40.7506\t-73.9972\n\
                   73301\t100\t30.3264\t-97.7713\n";
        let map = parse_texas_zips_tsv(tsv).unwrap();
        assert_eq!(map.len(), 2);
        assert_eq!(map.get("78701"), Some(&[-97.7426, 30.2706]));
        assert_eq!(map.get("73301"), Some(&[-97.7713, 30.3264]));
        assert!(!map.contains_key("10001"));
    }

    #[test]
    fn extracts_stored_txt_from_zip() {
        let name = b"zcta.txt";
        let body = b"GEOID\tINTPTLAT\tINTPTLONG\n78641\t30.5579\t-97.9137\n";
        let mut zip = Vec::new();
        zip.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        zip.extend_from_slice(&20u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes()); // stored
        zip.extend_from_slice(&[0u8; 8]);
        zip.extend_from_slice(&(body.len() as u32).to_le_bytes());
        zip.extend_from_slice(&(body.len() as u32).to_le_bytes());
        zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(name);
        zip.extend_from_slice(body);
        let extracted = extract_first_txt_from_zip(&zip).unwrap();
        let map = parse_texas_zips_tsv(&extracted).unwrap();
        assert_eq!(map.get("78641"), Some(&[-97.9137, 30.5579]));
    }
}
