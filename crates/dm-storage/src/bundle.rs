use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::path::Path;

use dm_core::{Scene, SCHEMA_VERSION};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::atomic::{atomic_write_bytes, sanitize_relative_path, to_zip_entry_name};
use crate::error::StorageError;

pub const BUNDLE_MANIFEST_NAME: &str = "manifest.json";
pub const BUNDLE_SCENE_NAME: &str = "scene.json";
pub const BUNDLE_ASSETS_PREFIX: &str = "assets/";

/// Metadata stored inside every `.dmproj` ZIP bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleManifest {
    pub schema_version: u32,
    pub app_name: String,
    pub created_epoch_ms: i64,
}

impl BundleManifest {
    pub fn current(created_epoch_ms: i64) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            app_name: "Mosyn Studio".to_string(),
            created_epoch_ms,
        }
    }
}

/// Decoded contents of a `.dmproj` project bundle.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedBundle {
    pub manifest: BundleManifest,
    pub scene: Scene,
    /// Relative asset path (inside `assets/`, forward-slash separated) -> raw bytes.
    pub assets: BTreeMap<String, Vec<u8>>,
}

/// Serializes a [`Scene`] and embedded assets into an atomic `.dmproj` ZIP archive.
pub fn save_bundle(
    path: &Path,
    scene: &Scene,
    assets: &BTreeMap<String, Vec<u8>>,
) -> Result<(), StorageError> {
    let manifest = BundleManifest::current(scene.modified_epoch_ms);
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
    let scene_bytes = serde_json::to_vec_pretty(scene)?;

    let mut buffer = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut buffer);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        writer.start_file(BUNDLE_MANIFEST_NAME, opts)?;
        writer.write_all(&manifest_bytes).map_err(|source| StorageError::Io {
            path: path.to_path_buf(),
            source,
        })?;

        writer.start_file(BUNDLE_SCENE_NAME, opts)?;
        writer.write_all(&scene_bytes).map_err(|source| StorageError::Io {
            path: path.to_path_buf(),
            source,
        })?;

        for (rel_key, data) in assets {
            let safe_rel = sanitize_relative_path(rel_key)?;
            let entry_name = format!("{BUNDLE_ASSETS_PREFIX}{}", to_zip_entry_name(&safe_rel)?);
            writer.start_file(entry_name, opts)?;
            writer.write_all(data).map_err(|source| StorageError::Io {
                path: path.to_path_buf(),
                source,
            })?;
        }

        writer.finish()?;
    }

    atomic_write_bytes(path, buffer.get_ref())
}

/// Loads a `.dmproj` archive, validating every ZIP entry path against *zip slip*
/// and automatically migrating older `schema_version` payloads to [`SCHEMA_VERSION`].
pub fn load_bundle(path: &Path) -> Result<LoadedBundle, StorageError> {
    let file = File::open(path).map_err(|source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let mut archive = ZipArchive::new(file)?;

    // Validate all entry names up front before reading payloads.
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        let raw_name = entry.name()?.to_string();
        if entry.is_dir() {
            // Still guard directory names against traversal.
            let trimmed = raw_name.trim_end_matches('/');
            if !trimmed.is_empty() {
                sanitize_relative_path(trimmed)?;
            }
            continue;
        }
        sanitize_relative_path(&raw_name)?;
    }

    let manifest_bytes = read_entry(&mut archive, BUNDLE_MANIFEST_NAME)?;
    let manifest: BundleManifest = serde_json::from_slice(&manifest_bytes)?;
    if manifest.schema_version > SCHEMA_VERSION {
        return Err(StorageError::UnsupportedSchemaVersion {
            found: manifest.schema_version,
            max_supported: SCHEMA_VERSION,
        });
    }

    let scene_bytes = read_entry(&mut archive, BUNDLE_SCENE_NAME)?;
    let raw_scene: Value = serde_json::from_slice(&scene_bytes)?;
    let migrated = migrate_scene_value(raw_scene, manifest.schema_version)?;
    let scene: Scene = serde_json::from_value(migrated)?;

    let mut assets = BTreeMap::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name()?.replace('\\', "/");
        if let Some(rest) = name.strip_prefix(BUNDLE_ASSETS_PREFIX) {
            let safe_rel = sanitize_relative_path(rest)?;
            let key = to_zip_entry_name(&safe_rel)?;
            let mut data = Vec::new();
            entry.read_to_end(&mut data).map_err(|source| StorageError::Io {
                path: path.to_path_buf(),
                source,
            })?;
            assets.insert(key, data);
        }
    }

    Ok(LoadedBundle {
        manifest,
        scene,
        assets,
    })
}

/// Safely extracts `assets/` entries from a `.dmproj` archive into `dest_dir`,
/// rejecting any path traversal attempt or symlink entry.
pub fn extract_assets_to(bundle_path: &Path, dest_dir: &Path) -> Result<usize, StorageError> {
    let file = File::open(bundle_path).map_err(|source| StorageError::Io {
        path: bundle_path.to_path_buf(),
        source,
    })?;
    let mut archive = ZipArchive::new(file)?;
    fs::create_dir_all(dest_dir).map_err(|source| StorageError::Io {
        path: dest_dir.to_path_buf(),
        source,
    })?;

    let mut extracted = 0_usize;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let raw_name = entry.name()?.to_string();
        if entry.is_dir() {
            let trimmed = raw_name.trim_end_matches('/');
            if !trimmed.is_empty() {
                sanitize_relative_path(trimmed)?;
            }
            continue;
        }
        // Validate full entry path first.
        sanitize_relative_path(&raw_name)?;

        // Reject Unix symlinks if present.
        if let Some(mode) = entry.unix_mode() {
            if (mode & 0o170000) == 0o120000 {
                return Err(StorageError::UnsafePath(raw_name));
            }
        }

        let normalized = raw_name.replace('\\', "/");
        if let Some(rest) = normalized.strip_prefix(BUNDLE_ASSETS_PREFIX) {
            let safe_rel = sanitize_relative_path(rest)?;
            let target = dest_dir.join(&safe_rel);
            let mut data = Vec::new();
            entry.read_to_end(&mut data).map_err(|source| StorageError::Io {
                path: bundle_path.to_path_buf(),
                source,
            })?;
            atomic_write_bytes(&target, &data)?;
            extracted += 1;
        }
    }

    Ok(extracted)
}

/// Migrates a serialized `Scene` JSON value from `from_version` step-by-step to [`SCHEMA_VERSION`].
pub fn migrate_scene_value(mut value: Value, from_version: u32) -> Result<Value, StorageError> {
    if from_version > SCHEMA_VERSION {
        return Err(StorageError::UnsupportedSchemaVersion {
            found: from_version,
            max_supported: SCHEMA_VERSION,
        });
    }

    let mut current = from_version;
    while current < SCHEMA_VERSION {
        match current {
            0 => {
                // Legacy v0 -> v1 migration:
                // - rename legacy `fps` field to `frames_per_hundred_seconds`
                // - populate default v1 metadata fields if missing
                let obj = value.as_object_mut().ok_or_else(|| StorageError::MigrationFailed {
                    from: 0,
                    to: 1,
                    reason: "root scene JSON must be an object".to_string(),
                })?;

                if let Some(fps_val) = obj.remove("fps") {
                    let fps = fps_val.as_f64().unwrap_or(30.0).max(1.0);
                    obj.entry("frames_per_hundred_seconds".to_string())
                        .or_insert_with(|| Value::from((fps * 100.0).round() as u32));
                }
                if !obj.contains_key("export_width") {
                    let w = obj.get("width").cloned().unwrap_or_else(|| Value::from(1920));
                    obj.insert("export_width".to_string(), w);
                }
                if !obj.contains_key("export_height") {
                    let h = obj.get("height").cloned().unwrap_or_else(|| Value::from(1080));
                    obj.insert("export_height".to_string(), h);
                }
                if !obj.contains_key("scene_type") {
                    obj.insert("scene_type".to_string(), Value::from("scene"));
                }
                if !obj.contains_key("thumbnail_time_ms") {
                    obj.insert("thumbnail_time_ms".to_string(), Value::from(0));
                }
                if !obj.contains_key("precompose") {
                    obj.insert("precompose".to_string(), Value::from("off"));
                }
                if !obj.contains_key("re_timing_method") {
                    obj.insert("re_timing_method".to_string(), Value::from("off"));
                }
                if !obj.contains_key("re_timing_in_mark_ms") {
                    obj.insert("re_timing_in_mark_ms".to_string(), Value::from(0));
                }
                if !obj.contains_key("re_timing_out_mark_ms") {
                    let dur = obj
                        .get("total_time_ms")
                        .cloned()
                        .unwrap_or_else(|| Value::from(10_000));
                    obj.insert("re_timing_out_mark_ms".to_string(), dur);
                }
                if !obj.contains_key("re_timing_adapt_frame_rate") {
                    obj.insert("re_timing_adapt_frame_rate".to_string(), Value::from(false));
                }
                if !obj.contains_key("bookmarks") {
                    obj.insert("bookmarks".to_string(), serde_json::json!({}));
                }
                if !obj.contains_key("media_info") {
                    obj.insert("media_info".to_string(), serde_json::json!({}));
                }
                if !obj.contains_key("elements") {
                    obj.insert("elements".to_string(), serde_json::json!([]));
                }
                if !obj.contains_key("modified_epoch_ms") {
                    obj.insert("modified_epoch_ms".to_string(), Value::from(0));
                }
                obj.insert("format_version".to_string(), Value::from(1));
                current = 1;
            }
            other => {
                return Err(StorageError::MigrationFailed {
                    from: other,
                    to: SCHEMA_VERSION,
                    reason: "no migration path registered".to_string(),
                });
            }
        }
    }

    Ok(value)
}

fn read_entry(archive: &mut ZipArchive<File>, name: &str) -> Result<Vec<u8>, StorageError> {
    let mut entry = match archive.by_name(name) {
        Ok(e) => e,
        Err(zip::result::ZipError::FileNotFound) => {
            return Err(StorageError::MissingEntry(name.to_string()));
        }
        Err(e) => return Err(StorageError::Zip(e)),
    };
    let mut out = Vec::new();
    entry
        .read_to_end(&mut out)
        .map_err(|source| StorageError::Io {
            path: name.into(),
            source,
        })?;
    Ok(out)
}
