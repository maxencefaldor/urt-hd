use crate::ibsp::{BspError, BspLoadOptions, IbspFile, LoadedBspMap};
use std::fs;
use std::io::{Cursor, Read};
use std::path::Path;
use zip::ZipArchive;

/// Lists all `maps/*.bsp` archive entry paths inside an in-memory `.pk3` (ZIP) buffer,
/// sorted deterministically.
pub fn list_pk3_maps(pk3_bytes: &[u8]) -> Result<Vec<String>, BspError> {
    let reader = Cursor::new(pk3_bytes);
    let mut archive = ZipArchive::new(reader).map_err(|e| BspError::Pk3Error(e.to_string()))?;

    let mut maps = Vec::new();
    for i in 0..archive.len() {
        let file = archive
            .by_index(i)
            .map_err(|e| BspError::Pk3Error(e.to_string()))?;
        if file.is_dir() {
            continue;
        }
        let name = file.name().replace('\\', "/");
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("maps/") && lower.ends_with(".bsp") {
            maps.push(name);
        }
    }

    maps.sort();
    Ok(maps)
}

/// Extracts `(map_stem, bsp_bytes)` for a matching `maps/*.bsp` entry from an in-memory `.pk3` buffer.
///
/// If `map_filter` is `None`, selects the first `maps/*.bsp` entry (sorted lexicographically).
/// If `map_filter` is `Some(query)`, matches case-insensitively against the full entry path,
/// file name (`foo.bsp`), or map stem (`foo`).
pub fn extract_bsp_from_pk3(
    pk3_bytes: &[u8],
    map_filter: Option<&str>,
) -> Result<(String, Vec<u8>), BspError> {
    let maps = list_pk3_maps(pk3_bytes)?;
    if maps.is_empty() {
        return Err(BspError::NoBspInPk3);
    }

    let selected = match map_filter {
        Some(filter) => {
            let needle = filter.trim().to_ascii_lowercase();
            let needle_stem = needle
                .strip_prefix("maps/")
                .unwrap_or(&needle)
                .strip_suffix(".bsp")
                .unwrap_or_else(|| needle.strip_prefix("maps/").unwrap_or(&needle));

            maps.iter()
                .find(|entry| {
                    let lower = entry.to_ascii_lowercase();
                    let fname = lower.rsplit('/').next().unwrap_or(&lower);
                    let stem = fname.strip_suffix(".bsp").unwrap_or(fname);
                    lower == needle || fname == needle || stem == needle_stem
                })
                .cloned()
                .ok_or_else(|| BspError::MapNotFoundInPk3(filter.to_string()))?
        }
        None => maps[0].clone(),
    };

    let reader = Cursor::new(pk3_bytes);
    let mut archive = ZipArchive::new(reader).map_err(|e| BspError::Pk3Error(e.to_string()))?;
    let mut entry = archive
        .by_name(&selected)
        .map_err(|e| BspError::Pk3Error(e.to_string()))?;

    let mut bsp_bytes = Vec::with_capacity(entry.size() as usize);
    entry
        .read_to_end(&mut bsp_bytes)
        .map_err(|e| BspError::Pk3Error(e.to_string()))?;

    let stem = Path::new(&selected)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("bsp_map")
        .to_string();

    Ok((stem, bsp_bytes))
}

/// Loads and compiles a `.bsp` directly from an in-memory `.pk3` ZIP buffer.
/// Fully memory-backed so it works identically on native CLI/server and WASM browser drag-and-drop.
pub fn load_pk3_bytes(
    pk3_bytes: &[u8],
    map_filter: Option<&str>,
    options: BspLoadOptions,
) -> Result<LoadedBspMap, BspError> {
    let (map_name, bsp_bytes) = extract_bsp_from_pk3(pk3_bytes, map_filter)?;
    let ibsp = IbspFile::parse(&bsp_bytes)?;
    ibsp.compile(&map_name, options)
}

/// Reads a `.pk3` file from disk and compiles its embedded `.bsp` map.
pub fn load_pk3_file(
    path: &Path,
    map_filter: Option<&str>,
    options: BspLoadOptions,
) -> Result<LoadedBspMap, BspError> {
    let bytes = fs::read(path).map_err(|e| BspError::Io(e.to_string()))?;
    load_pk3_bytes(&bytes, map_filter, options)
}
