//! Periodic crash-recovery autosave stored separately from the user's original `.dmproj`.
//!
//! Files are written atomically to `%LOCALAPPDATA%\Mosyn\autosave\` (`recovery.dmproj` + `recovery.json`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use dm_core::Scene;
use serde::{Deserialize, Serialize};

use crate::atomic::atomic_write_bytes;
use crate::bundle::{load_bundle, save_bundle, LoadedBundle};
use crate::error::StorageError;

pub const AUTOSAVE_BUNDLE_NAME: &str = "recovery.dmproj";
pub const AUTOSAVE_META_NAME: &str = "recovery.json";

/// Metadata stored alongside `recovery.dmproj` so the UI can show a clean Recover/Discard prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutosaveMetadata {
    pub scene_title: String,
    pub original_bundle_path: Option<PathBuf>,
    pub recovery_bundle_path: PathBuf,
    pub saved_epoch_ms: i64,
}

/// Returns `<local_app_root>/autosave`.
pub fn autosave_dir_from_root(local_app_root: &Path) -> PathBuf {
    local_app_root.join("autosave")
}

/// Resolves the platform autosave directory (`%LOCALAPPDATA%\Mosyn\autosave\` on Windows).
pub fn resolve_autosave_dir() -> Result<PathBuf, StorageError> {
    let dirs = ProjectDirs::from("studio", "", "Mosyn")
        .ok_or(StorageError::AppDirsUnavailable)?;
    let root = dirs
        .data_local_dir()
        .parent()
        .unwrap_or_else(|| dirs.data_local_dir());
    Ok(autosave_dir_from_root(root))
}

/// Writes an atomic recovery snapshot without ever touching the user's original `.dmproj`.
pub fn write_autosave_snapshot(
    autosave_dir: &Path,
    scene: &Scene,
    assets: &BTreeMap<String, Vec<u8>>,
    original_bundle_path: Option<&Path>,
    saved_epoch_ms: i64,
) -> Result<AutosaveMetadata, StorageError> {
    fs::create_dir_all(autosave_dir).map_err(|source| StorageError::Io {
        path: autosave_dir.to_path_buf(),
        source,
    })?;

    let bundle_path = autosave_dir.join(AUTOSAVE_BUNDLE_NAME);
    save_bundle(&bundle_path, scene, assets)?;

    let meta = AutosaveMetadata {
        scene_title: scene.title.clone(),
        original_bundle_path: original_bundle_path.map(Path::to_path_buf),
        recovery_bundle_path: bundle_path,
        saved_epoch_ms,
    };
    let meta_bytes = serde_json::to_vec_pretty(&meta)?;
    atomic_write_bytes(&autosave_dir.join(AUTOSAVE_META_NAME), &meta_bytes)?;
    Ok(meta)
}

/// Checks for a valid crash-recovery metadata entry (without loading full asset bytes).
pub fn peek_autosave_metadata(autosave_dir: &Path) -> Option<AutosaveMetadata> {
    let meta_path = autosave_dir.join(AUTOSAVE_META_NAME);
    let bundle_path = autosave_dir.join(AUTOSAVE_BUNDLE_NAME);
    if !meta_path.is_file() || !bundle_path.is_file() {
        return None;
    }
    let bytes = fs::read(meta_path).ok()?;
    let meta: AutosaveMetadata = serde_json::from_slice(&bytes).ok()?;
    if meta.recovery_bundle_path.is_file() {
        Some(meta)
    } else {
        None
    }
}

/// Loads the latest valid recovery snapshot (`recovery.json` + `recovery.dmproj`).
pub fn load_latest_autosave(autosave_dir: &Path) -> Option<(AutosaveMetadata, LoadedBundle)> {
    let meta = peek_autosave_metadata(autosave_dir)?;
    let bundle = load_bundle(&meta.recovery_bundle_path).ok()?;
    Some((meta, bundle))
}

/// Deletes any pending autosave snapshot cleanly (called on manual save, recover, or discard).
pub fn clear_autosave(autosave_dir: &Path) {
    let _ = fs::remove_file(autosave_dir.join(AUTOSAVE_META_NAME));
    let _ = fs::remove_file(autosave_dir.join(AUTOSAVE_BUNDLE_NAME));
}
