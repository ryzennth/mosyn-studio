use std::fs::{self, File};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use uuid::Uuid;

use crate::error::StorageError;

/// Atomically writes `bytes` to `target` by creating a temporary file in the same directory,
/// syncing contents to disk, and renaming over `target`.
///
/// This prevents partial or corrupted files if the process exits unexpectedly during a write.
pub fn atomic_write_bytes(target: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    if !parent.as_os_str().is_empty() {
        fs::create_dir_all(parent).map_err(|source| StorageError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }

    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("tmp");
    let tmp_path = parent.join(format!(".{file_name}.{}.tmp", Uuid::new_v4().simple()));

    let write_res = (|| -> Result<(), StorageError> {
        let mut file = File::create(&tmp_path).map_err(|source| StorageError::Io {
            path: tmp_path.clone(),
            source,
        })?;
        file.write_all(bytes).map_err(|source| StorageError::Io {
            path: tmp_path.clone(),
            source,
        })?;
        file.sync_all().map_err(|source| StorageError::Io {
            path: tmp_path.clone(),
            source,
        })?;
        drop(file);
        fs::rename(&tmp_path, target).map_err(|source| StorageError::Io {
            path: target.to_path_buf(),
            source,
        })?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}

/// Validates a relative path from a ZIP archive or asset key to block *zip slip* / path traversal.
///
/// Rejects:
/// - empty paths or NUL bytes
/// - Windows drive prefixes (`C:\...`) or UNC paths
/// - leading `/` or `\`
/// - parent directory segments (`..`)
/// - current-dir tricks mixed with traversal
pub fn sanitize_relative_path(raw: &str) -> Result<PathBuf, StorageError> {
    if raw.is_empty() || raw.contains('\0') {
        return Err(StorageError::UnsafePath(raw.to_string()));
    }
    if raw.starts_with('/') || raw.starts_with('\\') {
        return Err(StorageError::UnsafePath(raw.to_string()));
    }
    // Reject Windows drive letter prefix even on non-Windows platforms.
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(StorageError::UnsafePath(raw.to_string()));
    }

    let normalized = raw.replace('\\', "/");
    let mut clean = PathBuf::new();
    for segment in normalized.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            return Err(StorageError::UnsafePath(raw.to_string()));
        }
        // Extra safety check against platform prefix/root interpretation.
        for comp in Path::new(segment).components() {
            match comp {
                Component::Normal(part) => clean.push(part),
                _ => return Err(StorageError::UnsafePath(raw.to_string())),
            }
        }
    }

    if clean.as_os_str().is_empty() {
        return Err(StorageError::UnsafePath(raw.to_string()));
    }
    Ok(clean)
}

/// Normalizes a validated relative path into a forward-slash ZIP entry name.
pub fn to_zip_entry_name(rel: &Path) -> Result<String, StorageError> {
    let mut parts = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(s) => {
                let text = s
                    .to_str()
                    .ok_or_else(|| StorageError::UnsafePath(rel.display().to_string()))?;
                parts.push(text);
            }
            _ => return Err(StorageError::UnsafePath(rel.display().to_string())),
        }
    }
    if parts.is_empty() {
        return Err(StorageError::UnsafePath(rel.display().to_string()));
    }
    Ok(parts.join("/"))
}
