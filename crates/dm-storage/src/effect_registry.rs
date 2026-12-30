use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use dm_core::{EffectCategory, EffectPreset, EffectSchema};

use crate::atomic::{atomic_write_bytes, sanitize_relative_path};
use crate::error::StorageError;

/// Loaded declarative effect definition paired with its WGSL shader source.
#[derive(Debug, Clone)]
pub struct LoadedEffect {
    pub schema: EffectSchema,
    pub wgsl_source: String,
}

/// Registry holding all loaded data-driven visual effects.
#[derive(Debug, Clone, Default)]
pub struct EffectRegistry {
    effects: BTreeMap<String, LoadedEffect>,
}

impl EffectRegistry {
    /// Loads every `*.toml` effect schema and its matching `*.wgsl` shader from `dir`.
    pub fn load_from_dir(dir: &Path) -> Result<Self, StorageError> {
        let mut reg = Self::default();
        let _ = reg.merge_from_dir(dir)?;
        Ok(reg)
    }

    /// Loads and merges every `*.toml` effect schema and its matching `*.wgsl` shader from `dir`
    /// into this registry (used for both built-in effects and installed `Effect` plugins).
    /// Returns the number of effects loaded from `dir`.
    pub fn merge_from_dir(&mut self, dir: &Path) -> Result<usize, StorageError> {
        if !dir.exists() {
            return Ok(0);
        }

        let mut toml_paths = Vec::new();
        for entry in fs::read_dir(dir).map_err(|source| StorageError::Io {
            path: dir.to_path_buf(),
            source,
        })? {
            let entry = entry.map_err(|source| StorageError::Io {
                path: dir.to_path_buf(),
                source,
            })?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("toml") {
                toml_paths.push(path);
            }
        }
        toml_paths.sort();

        let mut count = 0_usize;
        for toml_path in toml_paths {
            let text = fs::read_to_string(&toml_path).map_err(|source| StorageError::Io {
                path: toml_path.clone(),
                source,
            })?;
            let schema: EffectSchema = toml::from_str(&text)?;

            let shader_id = schema
                .passes
                .first()
                .map(|p| p.shader_id.as_str())
                .unwrap_or(schema.id.as_str());
            let safe_shader = sanitize_relative_path(&format!("{shader_id}.wgsl"))?;
            let wgsl_path = dir.join(safe_shader);
            let wgsl_source = fs::read_to_string(&wgsl_path).map_err(|source| StorageError::Io {
                path: wgsl_path,
                source,
            })?;

            self.effects
                .insert(schema.id.clone(), LoadedEffect { schema, wgsl_source });
            count += 1;
        }

        Ok(count)
    }

    pub fn len(&self) -> usize {
        self.effects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.effects.is_empty()
    }

    pub fn get(&self, id: &str) -> Option<&LoadedEffect> {
        self.effects.get(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &LoadedEffect> {
        self.effects.values()
    }

    pub fn search(&self, query: &str, category: Option<EffectCategory>) -> Vec<&LoadedEffect> {
        let q = query.trim().to_lowercase();
        self.effects
            .values()
            .filter(|e| {
                if let Some(cat) = category {
                    if e.schema.category != cat {
                        return false;
                    }
                }
                if q.is_empty() {
                    return true;
                }
                let cat_str = format!("{:?}", e.schema.category).to_lowercase();
                e.schema.name.to_lowercase().contains(&q)
                    || e.schema.description.to_lowercase().contains(&q)
                    || cat_str.contains(&q)
                    || e.schema.tags.iter().any(|t| t.to_lowercase().contains(&q))
            })
            .collect()
    }
}

/// Saves an [`EffectPreset`] atomically as JSON.
pub fn save_effect_preset(path: &Path, preset: &EffectPreset) -> Result<(), StorageError> {
    let bytes = serde_json::to_vec_pretty(preset)?;
    atomic_write_bytes(path, &bytes)
}

/// Loads an [`EffectPreset`] from JSON.
pub fn load_effect_preset(path: &Path) -> Result<EffectPreset, StorageError> {
    let bytes = fs::read(path).map_err(|source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// Lists all `*.json` effect presets in `dir`.
pub fn list_effect_presets(dir: &Path) -> Result<Vec<EffectPreset>, StorageError> {
    let mut out = Vec::new();
    if !dir.exists() {
        return Ok(out);
    }
    for entry in fs::read_dir(dir).map_err(|source| StorageError::Io {
        path: dir.to_path_buf(),
        source,
    })? {
        let entry = entry.map_err(|source| StorageError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("json") {
            if let Ok(preset) = load_effect_preset(&path) {
                out.push(preset);
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Saves a reusable [`SceneElement`] template atomically as JSON in `dir`.
pub fn save_local_element(
    dir: &Path,
    name: &str,
    element: &dm_core::SceneElement,
) -> Result<std::path::PathBuf, StorageError> {
    fs::create_dir_all(dir).map_err(|source| StorageError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    let slug: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .take(40)
        .collect();
    let clean_slug = slug.trim_matches('_');
    let stem = if clean_slug.is_empty() {
        "element"
    } else {
        clean_slug
    };
    let unique = uuid::Uuid::new_v4().simple().to_string();
    let filename = format!("{stem}_{}.json", &unique[..8]);
    let path = dir.join(filename);
    let bytes = serde_json::to_vec_pretty(element)?;
    atomic_write_bytes(&path, &bytes)?;
    Ok(path)
}

/// Lists all saved local element templates (`*.json`) in `dir`.
pub fn list_local_elements(
    dir: &Path,
) -> Result<Vec<(std::path::PathBuf, dm_core::SceneElement)>, StorageError> {
    let mut out = Vec::new();
    if !dir.exists() {
        return Ok(out);
    }
    for entry in fs::read_dir(dir).map_err(|source| StorageError::Io {
        path: dir.to_path_buf(),
        source,
    })? {
        let entry = entry.map_err(|source| StorageError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("json") {
            if let Ok(bytes) = fs::read(&path) {
                if let Ok(el) = serde_json::from_slice::<dm_core::SceneElement>(&bytes) {
                    out.push((path, el));
                }
            }
        }
    }
    out.sort_by(|a, b| a.1.label.cmp(&b.1.label));
    Ok(out)
}
