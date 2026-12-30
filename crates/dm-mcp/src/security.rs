//! Path validation and overwrite protection for `MosynMCP`.

use std::path::{Component, Path, PathBuf};

use crate::error::McpError;

/// Security policy governing file reads and writes performed via MCP tools.
#[derive(Debug, Clone, Default)]
pub struct PathPolicy {
    /// Optional workspace root directory. When `Some`, every resolved file path
    /// must remain strictly inside this canonical root directory.
    allowed_root: Option<PathBuf>,
}

impl PathPolicy {
    pub fn unrestricted() -> Self {
        Self { allowed_root: None }
    }

    pub fn confined_to(root: impl Into<PathBuf>) -> Result<Self, McpError> {
        let raw = root.into();
        let canonical = raw.canonicalize().map_err(|e| {
            McpError::SecurityViolation(format!(
                "cannot resolve allowed root '{}': {e}",
                raw.display()
            ))
        })?;
        Ok(Self {
            allowed_root: Some(canonical),
        })
    }

    pub fn allowed_root(&self) -> Option<&Path> {
        self.allowed_root.as_deref()
    }

    /// Validates an input or output file path against NUL bytes, traversal components,
    /// optional root confinement, and allowed file extensions.
    pub fn validate_path(
        &self,
        raw: &str,
        allowed_exts: &[&str],
    ) -> Result<PathBuf, McpError> {
        if raw.trim().is_empty() || raw.contains('\0') {
            return Err(McpError::SecurityViolation(
                "path must be non-empty and contain no NUL bytes".to_string(),
            ));
        }

        let candidate = Path::new(raw);
        if candidate
            .components()
            .any(|c| matches!(c, Component::ParentDir))
        {
            return Err(McpError::SecurityViolation(format!(
                "path traversal ('..') is forbidden: '{raw}'"
            )));
        }

        // Check extension allowlist when specified.
        if !allowed_exts.is_empty() {
            let ext = candidate
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if !allowed_exts.iter().any(|a| *a == ext) {
                return Err(McpError::SecurityViolation(format!(
                    "disallowed file extension '.{ext}' (allowed: {})",
                    allowed_exts.join(", ")
                )));
            }
        }

        let resolved = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else if let Some(root) = &self.allowed_root {
            root.join(candidate)
        } else {
            std::env::current_dir()?.join(candidate)
        };

        // Block writing/reading directly inside `.git` directory.
        for comp in resolved.components() {
            if let Component::Normal(part) = comp {
                if part.eq_ignore_ascii_case(".git") {
                    return Err(McpError::SecurityViolation(
                        "access to '.git' directory is forbidden".to_string(),
                    ));
                }
            }
        }

        if let Some(root) = &self.allowed_root {
            let check = resolve_for_containment(&resolved)?;
            if !check.starts_with(root) {
                return Err(McpError::SecurityViolation(format!(
                    "path '{}' escapes allowed root '{}'",
                    resolved.display(),
                    root.display()
                )));
            }
        }

        Ok(resolved)
    }

    /// Validates an output path and refuses to overwrite existing files unless `overwrite` is true
    /// (or the target equals `same_as_active`).
    pub fn validate_write_path(
        &self,
        raw: &str,
        allowed_exts: &[&str],
        overwrite: bool,
        same_as_active: Option<&Path>,
    ) -> Result<PathBuf, McpError> {
        let resolved = self.validate_path(raw, allowed_exts)?;
        if resolved.exists() && !overwrite {
            let matches_active = same_as_active.is_some_and(|a| paths_equivalent(a, &resolved));
            if !matches_active {
                return Err(McpError::FileExists(resolved.display().to_string()));
            }
        }
        Ok(resolved)
    }
}

fn paths_equivalent(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

/// Resolves a possibly-nonexistent target path using its nearest existing ancestor
/// so symlink escapes are caught even before the file is created.
fn resolve_for_containment(target: &Path) -> Result<PathBuf, McpError> {
    if target.exists() {
        return target.canonicalize().map_err(|e| {
            McpError::SecurityViolation(format!("failed to canonicalize '{}': {e}", target.display()))
        });
    }
    let mut suffix = Vec::new();
    let mut cursor = target;
    while !cursor.exists() {
        let Some(name) = cursor.file_name() else {
            return Err(McpError::SecurityViolation(format!(
                "cannot resolve ancestor for '{}'",
                target.display()
            )));
        };
        suffix.push(name.to_os_string());
        let Some(parent) = cursor.parent() else {
            return Err(McpError::SecurityViolation(format!(
                "cannot resolve parent for '{}'",
                target.display()
            )));
        };
        cursor = parent;
    }
    let mut base = cursor.canonicalize().map_err(|e| {
        McpError::SecurityViolation(format!("failed to canonicalize '{}': {e}", cursor.display()))
    })?;
    for part in suffix.into_iter().rev() {
        base.push(part);
    }
    Ok(base)
}
