//! Portable project utilities: resolving relative media paths, collecting external assets
//! into `<project_dir>/assets/`, detecting missing media, and relinking paths safely.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use dm_core::{ElementId, Scene};

use crate::error::StorageError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingMediaRef {
    pub element_id: ElementId,
    pub element_label: String,
    pub raw_path: String,
    pub is_audio: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CollectAssetsReport {
    pub copied_media: usize,
    pub copied_fonts: usize,
    pub skipped_missing: Vec<String>,
    pub rewritten_refs: usize,
}

/// Resolves a media path (absolute or relative to `project_dir`) into an OS `PathBuf`.
pub fn resolve_media_path(raw: &str, project_dir: Option<&Path>) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else if let Some(dir) = project_dir {
        dir.join(p)
    } else {
        p.to_path_buf()
    }
}

/// Recursively inspects a [`Scene`] (including nested groups) and reports every media/audio
/// reference whose resolved path does not currently exist on disk.
pub fn find_missing_media(scene: &Scene, project_dir: Option<&Path>) -> Vec<MissingMediaRef> {
    let mut out = Vec::new();
    collect_missing_recursive(scene, project_dir, &mut out);
    out
}

fn collect_missing_recursive(
    scene: &Scene,
    project_dir: Option<&Path>,
    out: &mut Vec<MissingMediaRef>,
) {
    for el in &scene.elements {
        if let Some(ref fm) = el.fill_media {
            if !fm.trim().is_empty() && !resolve_media_path(fm, project_dir).is_file() {
                out.push(MissingMediaRef {
                    element_id: el.id,
                    element_label: el.label.clone(),
                    raw_path: fm.clone(),
                    is_audio: false,
                });
            }
        }
        if let Some(ref au) = el.audio_src {
            if !au.trim().is_empty() && !resolve_media_path(au, project_dir).is_file() {
                out.push(MissingMediaRef {
                    element_id: el.id,
                    element_label: el.label.clone(),
                    raw_path: au.clone(),
                    is_audio: true,
                });
            }
        }
        if let Some(ref nested) = el.nested_scene {
            collect_missing_recursive(nested, project_dir, out);
        }
    }
}

/// Copies all reachable external media/audio referenced by `scene` (and optional `custom_fonts`)
/// into `<project_dir>/assets/` (or `<project_dir>/assets/fonts/`) and rewrites all scene
/// references to clean forward-slash relative paths (`assets/<filename>`).
pub fn collect_assets_into_dir(
    scene: &mut Scene,
    project_dir: &Path,
    custom_fonts: &[PathBuf],
) -> Result<CollectAssetsReport, StorageError> {
    let assets_dir = project_dir.join("assets");
    fs::create_dir_all(&assets_dir).map_err(|source| StorageError::Io {
        path: assets_dir.clone(),
        source,
    })?;

    let mut report = CollectAssetsReport::default();
    let mut path_map: BTreeMap<String, String> = BTreeMap::new();
    let mut used_names: BTreeSet<String> = BTreeSet::new();
    let mut skipped_set: BTreeSet<String> = BTreeSet::new();

    collect_scene_media_recursive(
        scene,
        project_dir,
        &assets_dir,
        &mut path_map,
        &mut used_names,
        &mut skipped_set,
        &mut report,
    )?;

    report.skipped_missing = skipped_set.into_iter().collect();

    // Copy optional custom fonts into `<project_dir>/assets/fonts/`.
    if !custom_fonts.is_empty() {
        let fonts_dir = assets_dir.join("fonts");
        fs::create_dir_all(&fonts_dir).map_err(|source| StorageError::Io {
            path: fonts_dir.clone(),
            source,
        })?;
        for src in custom_fonts {
            if !src.is_file() {
                continue;
            }
            let Some(name) = src.file_name() else {
                continue;
            };
            let dst = fonts_dir.join(name);
            if src != &dst {
                fs::copy(src, &dst).map_err(|source| StorageError::Io {
                    path: dst.clone(),
                    source,
                })?;
                report.copied_fonts += 1;
            }
        }
    }

    Ok(report)
}

fn collect_scene_media_recursive(
    scene: &mut Scene,
    project_dir: &Path,
    assets_dir: &Path,
    path_map: &mut BTreeMap<String, String>,
    used_names: &mut BTreeSet<String>,
    skipped_missing: &mut BTreeSet<String>,
    report: &mut CollectAssetsReport,
) -> Result<(), StorageError> {
    let mut media_info_updates: Vec<(String, String)> = Vec::new();

    for el in &mut scene.elements {
        if let Some(raw) = el.fill_media.clone() {
            if let Some(rel) = copy_or_reuse_asset(
                &raw,
                project_dir,
                assets_dir,
                path_map,
                used_names,
                skipped_missing,
                report,
            )? {
                if rel != raw {
                    media_info_updates.push((raw, rel.clone()));
                    el.fill_media = Some(rel);
                    report.rewritten_refs += 1;
                }
            }
        }
        if let Some(raw) = el.audio_src.clone() {
            if let Some(rel) = copy_or_reuse_asset(
                &raw,
                project_dir,
                assets_dir,
                path_map,
                used_names,
                skipped_missing,
                report,
            )? {
                if rel != raw {
                    media_info_updates.push((raw, rel.clone()));
                    el.audio_src = Some(rel);
                    report.rewritten_refs += 1;
                }
            }
        }
        if let Some(nested) = el.nested_scene.as_mut() {
            collect_scene_media_recursive(
                nested,
                project_dir,
                assets_dir,
                path_map,
                used_names,
                skipped_missing,
                report,
            )?;
        }
    }

    for (old_key, new_key) in media_info_updates {
        if let Some(mut info) = scene.media_info.remove(&old_key) {
            info.path = new_key.clone();
            scene.media_info.insert(new_key, info);
        }
    }
    Ok(())
}

fn copy_or_reuse_asset(
    raw: &str,
    project_dir: &Path,
    assets_dir: &Path,
    path_map: &mut BTreeMap<String, String>,
    used_names: &mut BTreeSet<String>,
    skipped_missing: &mut BTreeSet<String>,
    report: &mut CollectAssetsReport,
) -> Result<Option<String>, StorageError> {
    if raw.trim().is_empty() {
        return Ok(None);
    }
    if let Some(existing) = path_map.get(raw) {
        return Ok(Some(existing.clone()));
    }
    let resolved = resolve_media_path(raw, Some(project_dir));
    if !resolved.is_file() {
        skipped_missing.insert(raw.to_string());
        return Ok(None);
    }

    // If the file is already inside `<project_dir>/assets/`, reuse its relative path directly.
    if let Ok(rel_in_project) = resolved.strip_prefix(project_dir) {
        let rel_str = rel_in_project.to_string_lossy().replace('\\', "/");
        if rel_str.starts_with("assets/") {
            path_map.insert(raw.to_string(), rel_str.clone());
            return Ok(Some(rel_str));
        }
    }

    let file_name = unique_asset_filename(&resolved, used_names);
    let dst = assets_dir.join(&file_name);
    fs::copy(&resolved, &dst).map_err(|source| StorageError::Io {
        path: dst.clone(),
        source,
    })?;
    let rel = format!("assets/{file_name}");
    path_map.insert(raw.to_string(), rel.clone());
    report.copied_media += 1;
    Ok(Some(rel))
}

fn unique_asset_filename(src: &Path, used_names: &mut BTreeSet<String>) -> String {
    let base_name = src
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("asset.bin");
    if used_names.insert(base_name.to_ascii_lowercase()) {
        return base_name.to_string();
    }
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("asset");
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("");
    for idx in 1..10_000 {
        let candidate = if ext.is_empty() {
            format!("{stem}_{idx}")
        } else {
            format!("{stem}_{idx}.{ext}")
        };
        if used_names.insert(candidate.to_ascii_lowercase()) {
            return candidate;
        }
    }
    base_name.to_string()
}

/// Rewrites every reference matching `old_path` (`fill_media`, `audio_src`, `media_info`)
/// recursively across the scene and nested groups. Returns the number of references updated.
pub fn relink_media_path(scene: &mut Scene, old_path: &str, new_path: &str) -> usize {
    let mut count = 0;
    for el in &mut scene.elements {
        if el.fill_media.as_deref() == Some(old_path) {
            el.fill_media = Some(new_path.to_string());
            count += 1;
        }
        if el.audio_src.as_deref() == Some(old_path) {
            el.audio_src = Some(new_path.to_string());
            count += 1;
        }
        if let Some(nested) = el.nested_scene.as_mut() {
            count += relink_media_path(nested, old_path, new_path);
        }
    }
    if let Some(mut info) = scene.media_info.remove(old_path) {
        info.path = new_path.to_string();
        scene.media_info.insert(new_path.to_string(), info);
    }
    count
}
