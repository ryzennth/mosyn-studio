//! Offline-first Plugin Store catalog schema, HTTP fetcher, and SHA-256 verified downloader.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::PluginError;
use crate::manifest::{
    validate_plugin_id, validate_safe_url, validate_sha256_hex, PluginKind, PluginPermission,
    PLUGIN_API_VERSION,
};
use crate::registry::MAX_PLUGIN_ZIP_BYTES;
use crate::sha256::sha256_file_hex;

pub const STORE_SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_PLUGIN_STORE_URL: &str =
    "https://raw.githubusercontent.com/ryzennth/mosyn-studio/main/plugins/registry.json";

/// Root JSON catalog served by a Mosyn Studio Plugin Store registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreCatalog {
    pub schema_version: u32,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub plugins: Vec<StorePluginEntry>,
}

/// Single downloadable plugin listing inside [`StoreCatalog`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorePluginEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: u32,
    pub kind: PluginKind,
    pub author: String,
    #[serde(default)]
    pub license: String,
    pub description: String,
    pub download_url: String,
    pub sha256: String,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<PluginPermission>,
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub source_repo: Option<String>,
}

impl StoreCatalog {
    pub fn from_json_str(raw: &str) -> Result<Self, PluginError> {
        let catalog: Self = serde_json::from_str(raw)?;
        catalog.validate()?;
        Ok(catalog)
    }

    pub fn load_from_file(path: &Path) -> Result<Self, PluginError> {
        let raw = fs::read_to_string(path).map_err(|source| PluginError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_json_str(&raw)
    }

    pub fn validate(&self) -> Result<(), PluginError> {
        if self.schema_version != STORE_SCHEMA_VERSION {
            return Err(PluginError::InvalidCatalog(format!(
                "unsupported schema_version {} (expected {STORE_SCHEMA_VERSION})",
                self.schema_version
            )));
        }
        for p in &self.plugins {
            validate_plugin_id(&p.id)?;
            if p.api_version != PLUGIN_API_VERSION {
                return Err(PluginError::UnsupportedApiVersion {
                    found: p.api_version,
                    expected: PLUGIN_API_VERSION,
                });
            }
            if p.name.trim().is_empty() {
                return Err(PluginError::InvalidCatalog(format!(
                    "plugin '{}' has empty name",
                    p.id
                )));
            }
            validate_safe_url(&p.download_url, "download_url")?;
            validate_sha256_hex(&p.sha256, "sha256")?;
        }
        Ok(())
    }

    pub fn search(&self, query: &str, kind: Option<PluginKind>) -> Vec<&StorePluginEntry> {
        let q = query.trim().to_ascii_lowercase();
        self.plugins
            .iter()
            .filter(|p| {
                if let Some(k) = kind {
                    if p.kind != k {
                        return false;
                    }
                }
                if q.is_empty() {
                    return true;
                }
                p.name.to_ascii_lowercase().contains(&q)
                    || p.description.to_ascii_lowercase().contains(&q)
                    || p.author.to_ascii_lowercase().contains(&q)
                    || p.id.to_ascii_lowercase().contains(&q)
                    || p.tags.iter().any(|t| t.to_ascii_lowercase().contains(&q))
            })
            .collect()
    }
}

/// Resolves the active store URL (user override or official default).
pub fn resolve_store_url(configured: Option<&str>) -> &str {
    if let Some(raw) = configured {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return trimmed;
        }
    }
    DEFAULT_PLUGIN_STORE_URL
}

/// Fetches and validates a remote [`StoreCatalog`] JSON (call only on explicit user action).
pub fn fetch_catalog(url: &str) -> Result<StoreCatalog, PluginError> {
    validate_safe_url(url, "store_url")?;
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .new_agent();
    let mut resp = agent
        .get(url)
        .header("User-Agent", concat!("MosynStudio/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|e| PluginError::Network(e.to_string()))?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(PluginError::Network(format!(
            "store registry returned HTTP {status}"
        )));
    }
    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| PluginError::Network(e.to_string()))?;
    StoreCatalog::from_json_str(&body)
}

/// Atomically downloads a plugin ZIP archive to `dest_zip` (via `.part` rename),
/// reports progress `0.0..=1.0`, supports cancellation, and verifies its SHA-256 digest.
pub fn download_plugin_zip_verified(
    url: &str,
    expected_sha256: &str,
    dest_zip: &Path,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(f32),
) -> Result<PathBuf, PluginError> {
    validate_safe_url(url, "download_url")?;
    validate_sha256_hex(expected_sha256, "sha256")?;

    if let Some(parent) = dest_zip.parent() {
        fs::create_dir_all(parent).map_err(|source| PluginError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let part_path = dest_zip.with_extension("zip.part");

    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .new_agent();
    let mut resp = agent
        .get(url)
        .header("User-Agent", concat!("MosynStudio/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|e| PluginError::Network(e.to_string()))?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(PluginError::Network(format!(
            "download failed with HTTP {status}"
        )));
    }

    let content_len = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    if content_len > MAX_PLUGIN_ZIP_BYTES {
        return Err(PluginError::ArchiveLimit(format!(
            "remote plugin is {content_len} bytes (max {MAX_PLUGIN_ZIP_BYTES})"
        )));
    }

    let mut file = File::create(&part_path).map_err(|source| PluginError::Io {
        path: part_path.clone(),
        source,
    })?;
    let mut reader = resp.body_mut().as_reader();
    let mut buf = [0u8; 32768];
    let mut downloaded = 0_u64;

    loop {
        if cancel.load(Ordering::Relaxed) {
            drop(file);
            let _ = fs::remove_file(&part_path);
            return Err(PluginError::Cancelled);
        }
        let n = reader.read(&mut buf).map_err(|e| {
            let _ = fs::remove_file(&part_path);
            PluginError::Network(e.to_string())
        })?;
        if n == 0 {
            break;
        }
        downloaded = downloaded.saturating_add(n as u64);
        if downloaded > MAX_PLUGIN_ZIP_BYTES {
            drop(file);
            let _ = fs::remove_file(&part_path);
            return Err(PluginError::ArchiveLimit(format!(
                "download exceeded {MAX_PLUGIN_ZIP_BYTES} bytes"
            )));
        }
        file.write_all(&buf[..n]).map_err(|source| {
            let _ = fs::remove_file(&part_path);
            PluginError::Io {
                path: part_path.clone(),
                source,
            }
        })?;
        if content_len > 0 {
            on_progress((downloaded as f32 / content_len as f32).clamp(0.0, 1.0));
        }
    }
    file.sync_all().map_err(|source| PluginError::Io {
        path: part_path.clone(),
        source,
    })?;
    drop(file);

    let actual_sha = sha256_file_hex(&part_path)?;
    let exp_norm = expected_sha256.trim().to_ascii_lowercase();
    if actual_sha != exp_norm {
        let _ = fs::remove_file(&part_path);
        return Err(PluginError::ChecksumMismatch {
            expected: exp_norm,
            actual: actual_sha,
        });
    }

    fs::rename(&part_path, dest_zip).map_err(|source| PluginError::Io {
        path: dest_zip.to_path_buf(),
        source,
    })?;
    on_progress(1.0);
    Ok(dest_zip.to_path_buf())
}
