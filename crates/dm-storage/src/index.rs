use std::fs;
use std::path::{Path, PathBuf};

use dm_core::Scene;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::atomic::atomic_write_bytes;
use crate::bundle::{load_bundle, save_bundle};
use crate::error::StorageError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectSummary {
    pub id: Uuid,
    pub title: String,
    pub file_path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub duration_ms: i32,
    pub fphs: u32,
    pub thumbnail_path: Option<PathBuf>,
    pub modified_epoch_ms: i64,
    pub file_size_bytes: u64,
}

impl ProjectSummary {
    pub fn from_scene(scene: &Scene, file_path: PathBuf, file_size_bytes: u64) -> Self {
        Self {
            id: scene.id,
            title: scene.title.clone(),
            file_path,
            width: scene.width,
            height: scene.height,
            duration_ms: scene.total_time_ms,
            fphs: scene.frames_per_hundred_seconds,
            thumbnail_path: None,
            modified_epoch_ms: scene.modified_epoch_ms,
            file_size_bytes,
        }
    }
}

/// Lightweight JSON index for the Project Dashboard (`index.json`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ProjectIndex {
    pub version: u32,
    #[serde(default)]
    pub projects: Vec<ProjectSummary>,
}

impl ProjectIndex {
    pub const CURRENT_VERSION: u32 = 1;

    pub fn new() -> Self {
        Self {
            version: Self::CURRENT_VERSION,
            projects: Vec::new(),
        }
    }

    pub fn load(path: &Path) -> Result<Self, StorageError> {
        if !path.exists() {
            return Ok(Self::new());
        }
        let text = fs::read_to_string(path).map_err(|source| StorageError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn save(&self, path: &Path) -> Result<(), StorageError> {
        let bytes = serde_json::to_vec_pretty(self)?;
        atomic_write_bytes(path, &bytes)
    }

    pub fn upsert(&mut self, summary: ProjectSummary) {
        if let Some(existing) = self.projects.iter_mut().find(|p| p.id == summary.id) {
            *existing = summary;
        } else {
            self.projects.push(summary);
        }
        self.sort_by_modified_desc();
    }

    pub fn rename(&mut self, id: Uuid, new_title: impl Into<String>) -> Result<(), StorageError> {
        let title = new_title.into();
        let entry = self
            .projects
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| StorageError::ProjectNotFound(id.to_string()))?;
        entry.title = title;
        Ok(())
    }

    /// Duplicates a project bundle on disk with a new UUID & title and inserts it into the index.
    pub fn duplicate(
        &mut self,
        id: Uuid,
        projects_dir: &Path,
        new_title: impl Into<String>,
        now_epoch_ms: i64,
    ) -> Result<ProjectSummary, StorageError> {
        let src = self
            .projects
            .iter()
            .find(|p| p.id == id)
            .cloned()
            .ok_or_else(|| StorageError::ProjectNotFound(id.to_string()))?;

        let mut loaded = load_bundle(&src.file_path)?;
        loaded.scene.id = Uuid::new_v4();
        loaded.scene.title = new_title.into();
        loaded.scene.modified_epoch_ms = now_epoch_ms;

        let new_path = projects_dir.join(format!("{}.dmproj", loaded.scene.id.simple()));
        save_bundle(&new_path, &loaded.scene, &loaded.assets)?;
        let size = fs::metadata(&new_path)
            .map_err(|source| StorageError::Io {
                path: new_path.clone(),
                source,
            })?
            .len();

        let summary = ProjectSummary::from_scene(&loaded.scene, new_path, size);
        self.upsert(summary.clone());
        Ok(summary)
    }

    /// Removes a project entry from the index and optionally deletes its bundle & thumbnail files.
    pub fn delete(&mut self, id: Uuid, remove_files: bool) -> Result<ProjectSummary, StorageError> {
        let pos = self
            .projects
            .iter()
            .position(|p| p.id == id)
            .ok_or_else(|| StorageError::ProjectNotFound(id.to_string()))?;
        let removed = self.projects.remove(pos);

        if remove_files {
            if removed.file_path.exists() {
                fs::remove_file(&removed.file_path).map_err(|source| StorageError::Io {
                    path: removed.file_path.clone(),
                    source,
                })?;
            }
            if let Some(thumb) = &removed.thumbnail_path {
                if thumb.exists() {
                    let _ = fs::remove_file(thumb);
                }
            }
        }
        Ok(removed)
    }

    pub fn search(&self, query: &str) -> Vec<&ProjectSummary> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return self.projects.iter().collect();
        }
        self.projects
            .iter()
            .filter(|p| p.title.to_lowercase().contains(&q))
            .collect()
    }

    pub fn sort_by_modified_desc(&mut self) {
        self.projects
            .sort_by(|a, b| b.modified_epoch_ms.cmp(&a.modified_epoch_ms));
    }
}

/// Scans `dir` for `*.dmproj` bundles and returns summaries sorted from most recently
/// modified to oldest. Corrupt or unreadable bundles are skipped safely.
pub fn scan_projects_dir(dir: &Path) -> Vec<ProjectSummary> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_dmproj = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("dmproj"));
        if !is_dmproj {
            continue;
        }
        let Ok(loaded) = load_bundle(&path) else {
            continue;
        };
        let meta = fs::metadata(&path).ok();
        let file_size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let disk_mtime_ms = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let mut summary = ProjectSummary::from_scene(&loaded.scene, path, file_size);
        if disk_mtime_ms > summary.modified_epoch_ms {
            summary.modified_epoch_ms = disk_mtime_ms;
        }
        out.push(summary);
    }
    out.sort_by(|a, b| b.modified_epoch_ms.cmp(&a.modified_epoch_ms));
    out
}
