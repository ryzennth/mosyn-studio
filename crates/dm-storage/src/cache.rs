use std::fs;
use std::path::{Path, PathBuf};

use crate::error::StorageError;

/// Manages disk usage and cleanup for thumbnail and export caches.
#[derive(Debug, Clone)]
pub struct CacheManager {
    pub root_dir: PathBuf,
    pub thumbnails_dir: PathBuf,
    pub export_cache_dir: PathBuf,
}

impl CacheManager {
    pub fn new(root_dir: impl Into<PathBuf>) -> Self {
        let root_dir = root_dir.into();
        Self {
            thumbnails_dir: root_dir.join("thumbnails"),
            export_cache_dir: root_dir.join("exports"),
            root_dir,
        }
    }

    pub fn ensure_dirs(&self) -> Result<(), StorageError> {
        for dir in [&self.root_dir, &self.thumbnails_dir, &self.export_cache_dir] {
            fs::create_dir_all(dir).map_err(|source| StorageError::Io {
                path: dir.to_path_buf(),
                source,
            })?;
        }
        Ok(())
    }

    pub fn total_size_bytes(&self) -> Result<u64, StorageError> {
        dir_size_bytes(&self.root_dir)
    }

    pub fn thumbnails_size_bytes(&self) -> Result<u64, StorageError> {
        dir_size_bytes(&self.thumbnails_dir)
    }

    pub fn export_cache_size_bytes(&self) -> Result<u64, StorageError> {
        dir_size_bytes(&self.export_cache_dir)
    }

    /// Removes all cached files under `export_cache_dir` and recreates the empty folder.
    /// Returns the number of bytes freed.
    pub fn clear_export_cache(&self) -> Result<u64, StorageError> {
        clear_dir_contents(&self.export_cache_dir)
    }

    /// Removes all cached files under `thumbnails_dir` and recreates the empty folder.
    /// Returns the number of bytes freed.
    pub fn clear_thumbnails(&self) -> Result<u64, StorageError> {
        clear_dir_contents(&self.thumbnails_dir)
    }

    /// Clears both thumbnails and export cache, returning total bytes freed.
    pub fn clear_all(&self) -> Result<u64, StorageError> {
        let freed = self.clear_thumbnails()? + self.clear_export_cache()?;
        Ok(freed)
    }
}

fn dir_size_bytes(dir: &Path) -> Result<u64, StorageError> {
    if !dir.exists() {
        return Ok(0);
    }
    let mut total = 0_u64;
    for entry in fs::read_dir(dir).map_err(|source| StorageError::Io {
        path: dir.to_path_buf(),
        source,
    })? {
        let entry = entry.map_err(|source| StorageError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        let meta = entry.metadata().map_err(|source| StorageError::Io {
            path: path.clone(),
            source,
        })?;
        if meta.is_dir() {
            total += dir_size_bytes(&path)?;
        } else if meta.is_file() {
            total += meta.len();
        }
    }
    Ok(total)
}

fn clear_dir_contents(dir: &Path) -> Result<u64, StorageError> {
    if !dir.exists() {
        return Ok(0);
    }
    let freed = dir_size_bytes(dir)?;
    for entry in fs::read_dir(dir).map_err(|source| StorageError::Io {
        path: dir.to_path_buf(),
        source,
    })? {
        let entry = entry.map_err(|source| StorageError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        let meta = entry.metadata().map_err(|source| StorageError::Io {
            path: path.clone(),
            source,
        })?;
        if meta.is_dir() {
            fs::remove_dir_all(&path).map_err(|source| StorageError::Io {
                path: path.clone(),
                source,
            })?;
        } else {
            fs::remove_file(&path).map_err(|source| StorageError::Io {
                path: path.clone(),
                source,
            })?;
        }
    }
    Ok(freed)
}
