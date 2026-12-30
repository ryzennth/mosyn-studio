//! Local Plugin Manager & Registry (`%LOCALAPPDATA%\Mosyn\plugins\`).

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use directories::ProjectDirs;
use dm_storage::{atomic_write_bytes, sanitize_relative_path};
use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use crate::error::PluginError;
use crate::manifest::{validate_plugin_id, PluginKind, PluginManifest, PLUGIN_MANIFEST_FILE};
use crate::sha256::sha256_file_hex;

pub const PLUGINS_STATE_FILE: &str = "plugins_state.json";
pub const MAX_PLUGIN_ZIP_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_EXTRACTED_BYTES: u64 = 512 * 1024 * 1024;
pub const MAX_ARCHIVE_FILES: usize = 1000;

/// Persistent enable/disable and provenance record for an installed plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginStateEntry {
    pub enabled: bool,
    pub installed_epoch_ms: i64,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub sha256: Option<String>,
}

impl Default for PluginStateEntry {
    fn default() -> Self {
        Self {
            enabled: true,
            installed_epoch_ms: now_epoch_ms(),
            source: "local".to_string(),
            sha256: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginsState {
    #[serde(default)]
    pub entries: BTreeMap<String, PluginStateEntry>,
}

/// An installed, validated plugin discovered in the local plugins directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledPlugin {
    pub manifest: PluginManifest,
    pub install_dir: PathBuf,
    pub enabled: bool,
    pub source: String,
    pub sha256: Option<String>,
    pub installed_epoch_ms: i64,
}

/// Resolves the standard OS local plugins root (`%LOCALAPPDATA%\Mosyn\plugins\` on Windows).
pub fn resolve_plugins_dir() -> Result<PathBuf, PluginError> {
    let dirs = ProjectDirs::from("studio", "", "Mosyn")
        .ok_or_else(|| PluginError::Runtime("OS data directory unavailable".to_string()))?;
    let dir = dirs.data_local_dir().join("plugins");
    fs::create_dir_all(&dir).map_err(|source| PluginError::Io {
        path: dir.clone(),
        source,
    })?;
    Ok(dir)
}

/// Manages installed plugins, enable/disable state, safe ZIP installation, and uninstallation.
#[derive(Debug, Clone)]
pub struct PluginRegistry {
    root: PathBuf,
    state: PluginsState,
    installed: Vec<InstalledPlugin>,
}

impl PluginRegistry {
    pub fn load(root: PathBuf) -> Self {
        let _ = fs::create_dir_all(&root);
        let state_path = root.join(PLUGINS_STATE_FILE);
        let state = fs::read_to_string(&state_path)
            .ok()
            .and_then(|s| serde_json::from_str::<PluginsState>(&s).ok())
            .unwrap_or_default();
        let mut reg = Self {
            root,
            state,
            installed: Vec::new(),
        };
        reg.scan();
        reg
    }

    pub fn load_default() -> Self {
        let root = resolve_plugins_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("Mosyn").join("plugins"));
        Self::load(root)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn installed(&self) -> &[InstalledPlugin] {
        &self.installed
    }

    pub fn get(&self, id: &str) -> Option<&InstalledPlugin> {
        self.installed.iter().find(|p| p.manifest.id == id)
    }

    /// Re-scans `<root>/*/mosyn-plugin.toml`. Corrupt or invalid plugin folders are skipped safely.
    pub fn scan(&mut self) {
        self.installed.clear();
        let Ok(rd) = fs::read_dir(&self.root) else {
            return;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            // Skip staging/hidden temp folders.
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('.'))
            {
                continue;
            }
            let Ok(manifest) = PluginManifest::load_from_dir(&path) else {
                continue;
            };
            let st = self
                .state
                .entries
                .get(&manifest.id)
                .cloned()
                .unwrap_or_default();
            self.installed.push(InstalledPlugin {
                manifest,
                install_dir: path,
                enabled: st.enabled,
                source: st.source,
                sha256: st.sha256,
                installed_epoch_ms: st.installed_epoch_ms,
            });
        }
        self.installed
            .sort_by(|a, b| a.manifest.name.to_lowercase().cmp(&b.manifest.name.to_lowercase()));
    }

    /// Returns effect directories of all enabled `Effect` plugins for `EffectRegistry::merge_from_dir`.
    pub fn enabled_effect_dirs(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for p in &self.installed {
            if p.enabled && p.manifest.kind == PluginKind::Effect {
                if let Ok(rel) = sanitize_relative_path(p.manifest.effect_subdir()) {
                    let dir = p.install_dir.join(rel);
                    if dir.is_dir() {
                        out.push(dir);
                    }
                }
            }
        }
        out
    }

    /// Installs or upgrades a plugin from a `.zip` / `.mosynplugin` archive with zip-slip,
    /// archive-size, and optional SHA-256 verification.
    pub fn install_from_zip(
        &mut self,
        zip_path: &Path,
        expected_sha256: Option<&str>,
        source_label: &str,
    ) -> Result<PluginManifest, PluginError> {
        let meta = fs::metadata(zip_path).map_err(|source| PluginError::Io {
            path: zip_path.to_path_buf(),
            source,
        })?;
        if meta.len() > MAX_PLUGIN_ZIP_BYTES {
            return Err(PluginError::ArchiveLimit(format!(
                "archive is {} bytes (max {MAX_PLUGIN_ZIP_BYTES})",
                meta.len()
            )));
        }

        let actual_sha = sha256_file_hex(zip_path)?;
        if let Some(expected) = expected_sha256 {
            let exp_norm = expected.trim().to_ascii_lowercase();
            if !exp_norm.is_empty() && actual_sha != exp_norm {
                return Err(PluginError::ChecksumMismatch {
                    expected: exp_norm,
                    actual: actual_sha,
                });
            }
        }

        fs::create_dir_all(&self.root).map_err(|source| PluginError::Io {
            path: self.root.clone(),
            source,
        })?;
        let stage = tempfile::tempdir_in(&self.root).map_err(|source| PluginError::Io {
            path: self.root.clone(),
            source,
        })?;

        let file = File::open(zip_path).map_err(|source| PluginError::Io {
            path: zip_path.to_path_buf(),
            source,
        })?;
        let mut archive = ZipArchive::new(BufReader::new(file))?;
        if archive.len() > MAX_ARCHIVE_FILES {
            return Err(PluginError::ArchiveLimit(format!(
                "archive contains {} entries (max {MAX_ARCHIVE_FILES})",
                archive.len()
            )));
        }

        let mut total_extracted = 0_u64;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            let raw_name = entry.name()?.to_string();
            if raw_name.ends_with('/') || raw_name.ends_with('\\') {
                continue;
            }
            let rel = sanitize_relative_path(&raw_name)
                .map_err(|_| PluginError::UnsafePath(raw_name.clone()))?;
            let out_path = stage.path().join(rel);
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|source| PluginError::Io {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            total_extracted = total_extracted.saturating_add(entry.size());
            if total_extracted > MAX_EXTRACTED_BYTES {
                return Err(PluginError::ArchiveLimit(format!(
                    "extracted size exceeds {MAX_EXTRACTED_BYTES} bytes"
                )));
            }
            let mut out_file = File::create(&out_path).map_err(|source| PluginError::Io {
                path: out_path.clone(),
                source,
            })?;
            let copied = io::copy(&mut entry, &mut out_file).map_err(|source| PluginError::Io {
                path: out_path.clone(),
                source,
            })?;
            if copied > MAX_EXTRACTED_BYTES {
                return Err(PluginError::ArchiveLimit(format!(
                    "extracted file exceeds {MAX_EXTRACTED_BYTES} bytes"
                )));
            }
        }

        let plugin_root = locate_manifest_root(stage.path())?;
        let manifest = PluginManifest::load_from_dir(&plugin_root)?;
        self.commit_staged_dir(&plugin_root, &manifest, source_label, Some(actual_sha))?;
        Ok(manifest)
    }

    /// Installs or upgrades a plugin by copying a local development directory containing `mosyn-plugin.toml`.
    pub fn install_from_dir(&mut self, src_dir: &Path) -> Result<PluginManifest, PluginError> {
        let manifest = PluginManifest::load_from_dir(src_dir)?;
        fs::create_dir_all(&self.root).map_err(|source| PluginError::Io {
            path: self.root.clone(),
            source,
        })?;
        let stage = tempfile::tempdir_in(&self.root).map_err(|source| PluginError::Io {
            path: self.root.clone(),
            source,
        })?;
        copy_dir_recursive(src_dir, stage.path())?;
        self.commit_staged_dir(stage.path(), &manifest, "local_folder", None)?;
        Ok(manifest)
    }

    fn commit_staged_dir(
        &mut self,
        src_root: &Path,
        manifest: &PluginManifest,
        source_label: &str,
        sha256: Option<String>,
    ) -> Result<(), PluginError> {
        validate_plugin_id(&manifest.id)?;
        let target_dir = self.root.join(&manifest.id);
        if target_dir.exists() {
            fs::remove_dir_all(&target_dir).map_err(|source| PluginError::Io {
                path: target_dir.clone(),
                source,
            })?;
        }
        copy_dir_recursive(src_root, &target_dir)?;

        let prev_enabled = self
            .state
            .entries
            .get(&manifest.id)
            .map(|e| e.enabled)
            .unwrap_or(true);
        self.state.entries.insert(
            manifest.id.clone(),
            PluginStateEntry {
                enabled: prev_enabled,
                installed_epoch_ms: now_epoch_ms(),
                source: source_label.to_string(),
                sha256,
            },
        );
        self.save_state()?;
        self.scan();
        Ok(())
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<(), PluginError> {
        if self.get(id).is_none() {
            return Err(PluginError::NotFound(id.to_string()));
        }
        let entry = self.state.entries.entry(id.to_string()).or_default();
        entry.enabled = enabled;
        self.save_state()?;
        self.scan();
        Ok(())
    }

    pub fn uninstall(&mut self, id: &str) -> Result<(), PluginError> {
        validate_plugin_id(id)?;
        let target_dir = self.root.join(id);
        if !target_dir.exists() {
            return Err(PluginError::NotFound(id.to_string()));
        }
        fs::remove_dir_all(&target_dir).map_err(|source| PluginError::Io {
            path: target_dir,
            source,
        })?;
        self.state.entries.remove(id);
        self.save_state()?;
        self.scan();
        Ok(())
    }

    fn save_state(&self) -> Result<(), PluginError> {
        let bytes = serde_json::to_vec_pretty(&self.state)?;
        atomic_write_bytes(&self.root.join(PLUGINS_STATE_FILE), &bytes)?;
        Ok(())
    }
}

fn locate_manifest_root(stage_root: &Path) -> Result<PathBuf, PluginError> {
    if stage_root.join(PLUGIN_MANIFEST_FILE).is_file() {
        return Ok(stage_root.to_path_buf());
    }
    let mut dirs = Vec::new();
    let rd = fs::read_dir(stage_root).map_err(|source| PluginError::Io {
        path: stage_root.to_path_buf(),
        source,
    })?;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() && p.join(PLUGIN_MANIFEST_FILE).is_file() {
            dirs.push(p);
        }
    }
    if dirs.len() == 1 {
        return Ok(dirs.remove(0));
    }
    Err(PluginError::InvalidManifest(
        "archive must contain mosyn-plugin.toml at root or inside a single top-level folder"
            .to_string(),
    ))
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), PluginError> {
    fs::create_dir_all(dst).map_err(|source| PluginError::Io {
        path: dst.to_path_buf(),
        source,
    })?;
    let rd = fs::read_dir(src).map_err(|source| PluginError::Io {
        path: src.to_path_buf(),
        source,
    })?;
    for entry in rd {
        let entry = entry.map_err(|source| PluginError::Io {
            path: src.to_path_buf(),
            source,
        })?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if from.is_file() {
            fs::copy(&from, &to).map_err(|source| PluginError::Io { path: to, source })?;
        }
    }
    Ok(())
}

fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
