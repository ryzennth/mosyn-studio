use std::fs;
use std::path::{Path, PathBuf};

use directories::{ProjectDirs, UserDirs};
use serde::{Deserialize, Serialize};

use crate::atomic::atomic_write_bytes;
use crate::error::StorageError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiTheme {
    #[default]
    Dark,
    Desaturated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThumbBoundsMode {
    #[default]
    Element,
    Scene,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioResampler {
    Neighbor,
    Linear,
    #[default]
    SincLow,
    SincMid,
    SincHigh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewScale {
    #[default]
    Full,
    Half,
    Quarter,
}

impl PreviewScale {
    pub const ALL: [Self; 3] = [Self::Full, Self::Half, Self::Quarter];

    pub const fn factor(self) -> f32 {
        match self {
            Self::Full => 1.0,
            Self::Half => 0.5,
            Self::Quarter => 0.25,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Full => "Full 100%",
            Self::Half => "Half 50%",
            Self::Quarter => "Quarter 25%",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Full => "Full",
            Self::Half => "Half",
            Self::Quarter => "1/4",
        }
    }
}

/// User-facing desktop configuration persisted as `config.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub show_watermark: bool,
    pub low_quality_preview: bool,
    pub preview_scale: PreviewScale,
    pub touch_friendly_targets: bool,
    pub controlpad_accel: bool,
    pub thumb_bounds: ThumbBoundsMode,
    pub recent_media_size: usize,
    pub recent_media: Vec<String>,
    pub theme: UiTheme,
    pub audio_resampler: AudioResampler,
    pub max_cache_bytes: u64,
    pub max_undo_depth: usize,
    pub recent_effects: Vec<String>,
    pub favorite_effects: Vec<String>,
    pub recent_fonts: Vec<String>,
    pub favorite_fonts: Vec<String>,
    /// Optional user-provided Pexels API key (stored locally, never logged or hardcoded).
    pub pexels_api_key: String,
    /// Optional custom default projects directory (empty = `<Documents>/Mosyn Studio/Projects`).
    pub default_projects_dir: String,
    /// Recently opened `.dmproj` file paths (most recent first, capped at [`Self::MAX_RECENT_PROJECTS`]).
    pub recent_projects: Vec<String>,
    /// Optional custom Plugin Store catalog JSON URL (empty = official Mosyn Studio registry).
    pub plugin_store_url: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            show_watermark: false,
            low_quality_preview: false,
            preview_scale: PreviewScale::Full,
            touch_friendly_targets: false,
            controlpad_accel: false,
            thumb_bounds: ThumbBoundsMode::Element,
            recent_media_size: 20,
            recent_media: Vec::new(),
            theme: UiTheme::Dark,
            audio_resampler: AudioResampler::SincLow,
            max_cache_bytes: 1024 * 1024 * 1024, // 1 GiB
            max_undo_depth: 200,
            recent_effects: Vec::new(),
            favorite_effects: Vec::new(),
            recent_fonts: Vec::new(),
            favorite_fonts: Vec::new(),
            pexels_api_key: String::new(),
            default_projects_dir: String::new(),
            recent_projects: Vec::new(),
            plugin_store_url: String::new(),
        }
    }
}

impl AppConfig {
    pub const MAX_RECENT_PROJECTS: usize = 10;
    /// Loads `AppConfig` from `path`; returns [`Self::default`] when the file does not exist yet.
    pub fn load(path: &Path) -> Result<Self, StorageError> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(path).map_err(|source| StorageError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Ok(toml::from_str(&text)?)
    }

    /// Saves `AppConfig` atomically as formatted TOML.
    pub fn save(&self, path: &Path) -> Result<(), StorageError> {
        let text = toml::to_string_pretty(self)?;
        atomic_write_bytes(path, text.as_bytes())
    }

    /// Adds a media path to the front of `recent_media`, deduplicating and enforcing `recent_media_size`.
    pub fn push_recent_media(&mut self, media_path: impl Into<String>) {
        if self.recent_media_size == 0 {
            self.recent_media.clear();
            return;
        }
        let p = media_path.into();
        self.recent_media.retain(|existing| existing != &p);
        self.recent_media.insert(0, p);
        self.recent_media.truncate(self.recent_media_size);
    }

    /// Records a recently used effect ID (up to 12 entries).
    pub fn push_recent_effect(&mut self, effect_id: impl Into<String>) {
        let id = effect_id.into();
        self.recent_effects.retain(|e| e != &id);
        self.recent_effects.insert(0, id);
        self.recent_effects.truncate(12);
    }

    /// Toggles an effect ID in `favorite_effects`. Returns `true` if now favorited.
    pub fn toggle_favorite_effect(&mut self, effect_id: &str) -> bool {
        if let Some(pos) = self.favorite_effects.iter().position(|e| e == effect_id) {
            self.favorite_effects.remove(pos);
            false
        } else {
            self.favorite_effects.push(effect_id.to_string());
            true
        }
    }

    /// Records a recently used font ID (up to 12 entries).
    pub fn push_recent_font(&mut self, font_id: impl Into<String>) {
        let id = font_id.into();
        self.recent_fonts.retain(|f| f != &id);
        self.recent_fonts.insert(0, id);
        self.recent_fonts.truncate(12);
    }

    /// Toggles a font ID in `favorite_fonts`. Returns `true` if now favorited.
    pub fn toggle_favorite_font(&mut self, font_id: &str) -> bool {
        if let Some(pos) = self.favorite_fonts.iter().position(|f| f == font_id) {
            self.favorite_fonts.remove(pos);
            false
        } else {
            self.favorite_fonts.push(font_id.to_string());
            true
        }
    }

    /// Returns the effective default projects directory (configured override or shared Documents path).
    pub fn effective_projects_dir(&self) -> PathBuf {
        resolve_default_projects_dir(Some(&self.default_projects_dir))
    }

    /// Records a `.dmproj` path at the front of `recent_projects` (deduplicated, capped at 10).
    pub fn push_recent_project(&mut self, project_path: impl Into<String>) {
        let p = project_path.into();
        let trimmed = p.trim();
        if trimmed.is_empty() {
            return;
        }
        let key = trimmed.to_ascii_lowercase();
        self.recent_projects
            .retain(|existing| existing.to_ascii_lowercase() != key);
        self.recent_projects.insert(0, trimmed.to_string());
        self.recent_projects.truncate(Self::MAX_RECENT_PROJECTS);
    }

    /// Removes a path from `recent_projects`.
    pub fn remove_recent_project(&mut self, project_path: &str) {
        let key = project_path.trim().to_ascii_lowercase();
        self.recent_projects
            .retain(|existing| existing.to_ascii_lowercase() != key);
    }
}

/// Returns the shared OS default projects directory (`<Documents>/Mosyn Studio/Projects`).
pub fn default_projects_dir() -> PathBuf {
    if let Some(user_dirs) = UserDirs::new() {
        if let Some(docs) = user_dirs.document_dir() {
            return docs.join("Mosyn Studio").join("Projects");
        }
    }
    if let Some(proj_dirs) = ProjectDirs::from("studio", "", "Mosyn") {
        return proj_dirs.data_local_dir().join("projects");
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("Mosyn Studio")
        .join("Projects")
}

/// Resolves the active projects directory from an optional user setting, falling back
/// to [`default_projects_dir`] when unset or blank.
pub fn resolve_default_projects_dir(configured: Option<&str>) -> PathBuf {
    if let Some(raw) = configured {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    default_projects_dir()
}

/// Resolves and ensures the shared default projects directory exists on disk.
pub fn ensure_default_projects_dir(configured: Option<&str>) -> Result<PathBuf, StorageError> {
    let dir = resolve_default_projects_dir(configured);
    fs::create_dir_all(&dir).map_err(|source| StorageError::Io {
        path: dir.clone(),
        source,
    })?;
    Ok(dir)
}

/// Platform-appropriate local paths for config, projects, and cache.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_file: PathBuf,
    pub projects_dir: PathBuf,
    pub index_file: PathBuf,
    pub fonts_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub thumbnails_dir: PathBuf,
    pub export_cache_dir: PathBuf,
}

impl AppPaths {
    /// Resolves standard OS directories via `directories::ProjectDirs` (`%APPDATA%\Mosyn\`
    /// and `%LOCALAPPDATA%\Mosyn\` on Windows). If legacy `DesktopMotion` directories exist
    /// and the new directories do not yet contain those files, copies them non-destructively
    /// without removing the legacy folder.
    pub fn resolve() -> Result<Self, StorageError> {
        let dirs = ProjectDirs::from("studio", "", "Mosyn")
            .ok_or(StorageError::AppDirsUnavailable)?;
        let current = Self::from_roots(dirs.config_dir(), dirs.data_local_dir(), dirs.cache_dir());
        if let Some(legacy_dirs) = ProjectDirs::from("com", "DesktopMotion", "DesktopMotion") {
            let legacy = Self::from_roots(
                legacy_dirs.config_dir(),
                legacy_dirs.data_local_dir(),
                legacy_dirs.cache_dir(),
            );
            let _ = migrate_legacy_roots(&legacy, &current);
        }
        Ok(current)
    }

    /// Constructs paths from explicit roots (useful for portable mode and unit tests).
    pub fn from_roots(config_root: &Path, data_root: &Path, cache_root: &Path) -> Self {
        let projects_dir = data_root.join("projects");
        let fonts_dir = data_root.join("fonts");
        let cache_dir = cache_root.to_path_buf();
        Self {
            config_file: config_root.join("config.toml"),
            index_file: projects_dir.join("index.json"),
            projects_dir,
            fonts_dir,
            thumbnails_dir: cache_dir.join("thumbnails"),
            export_cache_dir: cache_dir.join("exports"),
            cache_dir,
        }
    }

    pub fn ensure_all(&self) -> Result<(), StorageError> {
        for dir in [
            self.config_file.parent().unwrap_or_else(|| Path::new(".")),
            &self.projects_dir,
            &self.fonts_dir,
            &self.thumbnails_dir,
            &self.export_cache_dir,
        ] {
            fs::create_dir_all(dir).map_err(|source| StorageError::Io {
                path: dir.to_path_buf(),
                source,
            })?;
        }
        Ok(())
    }
}

/// Non-destructively copies `config.toml`, `projects/`, `fonts/`, `presets/`, and `elements/`
/// from legacy `DesktopMotion` directories into `Mosyn` directories when target files do not
/// already exist. Rewrites project `file_path` entries inside `index.json` so migrated projects
/// point to their new copies inside `current.projects_dir`. Never deletes the legacy folder.
pub fn migrate_legacy_roots(legacy: &AppPaths, current: &AppPaths) -> usize {
    let mut copied = 0_usize;

    // 1. config.toml
    if legacy.config_file.is_file() && !current.config_file.exists() {
        if let Some(parent) = current.config_file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::copy(&legacy.config_file, &current.config_file).is_ok() {
            copied += 1;
        }
    }

    // 2. projects/, fonts/, presets/, elements/
    let legacy_data_root = legacy.projects_dir.parent();
    let current_data_root = current.projects_dir.parent();
    if let (Some(ld), Some(cd)) = (legacy_data_root, current_data_root) {
        for sub in ["projects", "fonts", "presets", "elements"] {
            let src_dir = ld.join(sub);
            let dst_dir = cd.join(sub);
            if src_dir.is_dir() {
                copied += copy_dir_missing_files(&src_dir, &dst_dir);
            }
        }
    }

    // 3. Rewrite copied `index.json` project paths to point to `current.projects_dir`
    if copied > 0 && current.index_file.is_file() {
        if let Ok(mut idx) = crate::index::ProjectIndex::load(&current.index_file) {
            let mut changed = false;
            for p in &mut idx.projects {
                if let Ok(rel) = p.file_path.strip_prefix(&legacy.projects_dir) {
                    p.file_path = current.projects_dir.join(rel);
                    changed = true;
                }
            }
            if changed {
                let _ = idx.save(&current.index_file);
            }
        }
    }

    copied
}

fn copy_dir_missing_files(src: &Path, dst: &Path) -> usize {
    let mut copied = 0_usize;
    let Ok(rd) = fs::read_dir(src) else {
        return 0;
    };
    if fs::create_dir_all(dst).is_err() {
        return 0;
    }
    for entry in rd.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copied += copy_dir_missing_files(&from, &to);
        } else if from.is_file() && !to.exists() && fs::copy(&from, &to).is_ok() {
            copied += 1;
        }
    }
    copied
}
