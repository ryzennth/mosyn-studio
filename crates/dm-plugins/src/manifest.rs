//! Standardized Mosyn Studio Plugin Manifest (`mosyn-plugin.toml`, API v1).

use std::fs;
use std::path::Path;

use dm_storage::sanitize_relative_path;
use serde::{Deserialize, Serialize};

use crate::error::PluginError;

pub const PLUGIN_API_VERSION: u32 = 1;
pub const PLUGIN_MANIFEST_FILE: &str = "mosyn-plugin.toml";

/// Supported plugin package types in Mosyn Studio Plugin Standard v1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginKind {
    /// Data-driven `.toml` + `.wgsl` shader effect pack loaded into `EffectRegistry`.
    Effect,
    /// Open XML template pack (`<mosyn-template version="1">`).
    TemplatePack,
    /// Standalone executable communicating via Mosyn Plugin Protocol v1 (JSON-RPC 2.0 stdio).
    /// Suitable for ASR/auto-caption (e.g. tinyasr/Whisper), stem separation, beat detection, etc.
    SidecarTool,
    /// Reusable Rhai expression / animation script presets.
    ScriptPack,
    /// Curated TTF/OTF font bundle.
    FontPack,
}

impl PluginKind {
    pub const ALL: [Self; 5] = [
        Self::Effect,
        Self::SidecarTool,
        Self::TemplatePack,
        Self::ScriptPack,
        Self::FontPack,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Effect => "Effect Pack",
            Self::SidecarTool => "Tool (Sidecar)",
            Self::TemplatePack => "Template Pack",
            Self::ScriptPack => "Script Pack",
            Self::FontPack => "Font Pack",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Effect => "Effects",
            Self::SidecarTool => "Tools",
            Self::TemplatePack => "Templates",
            Self::ScriptPack => "Scripts",
            Self::FontPack => "Fonts",
        }
    }
}

/// Explicit capability permissions declared in `mosyn-plugin.toml` for user transparency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginPermission {
    ReadScene,
    WriteSceneLayers,
    ReadProjectMedia,
    Subprocess,
    Network,
    FileRead,
    FileWrite,
}

impl PluginPermission {
    pub const fn label(self) -> &'static str {
        match self {
            Self::ReadScene => "Read Scene",
            Self::WriteSceneLayers => "Modify Layers",
            Self::ReadProjectMedia => "Read Media",
            Self::Subprocess => "Run Executable",
            Self::Network => "Network Access",
            Self::FileRead => "Read Files",
            Self::FileWrite => "Write Files",
        }
    }
}

/// Optional on-demand downloadable data model declared by a plugin (e.g. speech recognition weights).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginModelSpec {
    pub id: String,
    pub name: String,
    pub url: String,
    pub sha256: String,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default)]
    pub compressed: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
}

/// Root manifest parsed from `mosyn-plugin.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: u32,
    pub kind: PluginKind,
    pub description: String,
    pub author: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub repository: Option<String>,
    /// Relative entry path (executable for `sidecar_tool`, or subfolder like `"effects"` / `"templates"`).
    #[serde(default)]
    pub entry: Option<String>,
    #[serde(default)]
    pub min_mosyn_version: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<PluginPermission>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub models: Vec<PluginModelSpec>,
}

impl PluginManifest {
    /// Parses and validates a `mosyn-plugin.toml` string.
    pub fn from_toml_str(raw: &str) -> Result<Self, PluginError> {
        let manifest: Self = toml::from_str(raw)?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Reads, parses, and validates `<dir>/mosyn-plugin.toml`.
    pub fn load_from_dir(dir: &Path) -> Result<Self, PluginError> {
        let path = dir.join(PLUGIN_MANIFEST_FILE);
        let text = fs::read_to_string(&path).map_err(|source| PluginError::Io { path, source })?;
        Self::from_toml_str(&text)
    }

    /// Validates identifier rules, API version, safe relative paths, URLs, and sidecar requirements.
    pub fn validate(&self) -> Result<(), PluginError> {
        if self.api_version != PLUGIN_API_VERSION {
            return Err(PluginError::UnsupportedApiVersion {
                found: self.api_version,
                expected: PLUGIN_API_VERSION,
            });
        }
        validate_plugin_id(&self.id)?;
        if self.name.trim().is_empty() {
            return Err(PluginError::InvalidManifest("name must not be empty".to_string()));
        }
        if self.version.trim().is_empty() {
            return Err(PluginError::InvalidManifest("version must not be empty".to_string()));
        }
        if self.author.trim().is_empty() {
            return Err(PluginError::InvalidManifest("author must not be empty".to_string()));
        }

        if let Some(ref entry) = self.entry {
            sanitize_relative_path(entry).map_err(|_| PluginError::UnsafePath(entry.clone()))?;
        } else if self.kind == PluginKind::SidecarTool {
            return Err(PluginError::InvalidManifest(
                "sidecar_tool plugins must define 'entry' (relative path to executable)".to_string(),
            ));
        }

        if let Some(ref icon) = self.icon {
            sanitize_relative_path(icon).map_err(|_| PluginError::UnsafePath(icon.clone()))?;
        }

        if let Some(ref url) = self.homepage {
            validate_safe_url(url, "homepage")?;
        }
        if let Some(ref url) = self.repository {
            validate_safe_url(url, "repository")?;
        }

        for m in &self.models {
            validate_plugin_id(&m.id)?;
            if m.name.trim().is_empty() {
                return Err(PluginError::InvalidManifest(format!(
                    "model '{}' name must not be empty",
                    m.id
                )));
            }
            validate_safe_url(&m.url, "model.url")?;
            validate_sha256_hex(&m.sha256, "model.sha256")?;
        }

        Ok(())
    }

    /// Returns the subfolder holding `.toml` + `.wgsl` files for an `Effect` plugin.
    pub fn effect_subdir(&self) -> &str {
        self.entry.as_deref().unwrap_or("effects")
    }
}

/// Validates a plugin or model identifier: lowercase ASCII `[a-z0-9._-]`, length 3..=80,
/// cannot start/end with `.` or contain `..`.
pub fn validate_plugin_id(id: &str) -> Result<(), PluginError> {
    if id.len() < 3 || id.len() > 80 {
        return Err(PluginError::InvalidManifest(format!(
            "id '{id}' must be between 3 and 80 characters"
        )));
    }
    if id.starts_with('.') || id.ends_with('.') || id.contains("..") {
        return Err(PluginError::InvalidManifest(format!(
            "id '{id}' must not start/end with '.' or contain '..'"
        )));
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(PluginError::InvalidManifest(format!(
            "id '{id}' may only contain lowercase ASCII letters, digits, '.', '_', or '-'"
        )));
    }
    Ok(())
}

pub fn validate_safe_url(url: &str, field: &str) -> Result<(), PluginError> {
    let trimmed = url.trim();
    let ok = trimmed.starts_with("https://")
        || trimmed.starts_with("http://localhost")
        || trimmed.starts_with("http://127.0.0.1");
    if !ok {
        return Err(PluginError::InvalidManifest(format!(
            "{field} must use https:// (or http://localhost for local dev): '{trimmed}'"
        )));
    }
    Ok(())
}

pub fn validate_sha256_hex(raw: &str, field: &str) -> Result<(), PluginError> {
    let trimmed = raw.trim();
    if trimmed.len() != 64 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(PluginError::InvalidManifest(format!(
            "{field} must be a 64-character hex SHA-256 digest"
        )));
    }
    Ok(())
}

/// Scaffolds a ready-to-edit contributor starter plugin inside `target_dir`.
pub fn scaffold_starter_plugin(
    target_dir: &Path,
    id: &str,
    name: &str,
    author: &str,
    kind: PluginKind,
) -> Result<(), PluginError> {
    validate_plugin_id(id)?;
    fs::create_dir_all(target_dir).map_err(|source| PluginError::Io {
        path: target_dir.to_path_buf(),
        source,
    })?;

    let (entry_line, permissions, extra_files) = match kind {
        PluginKind::Effect => (
            "entry = \"effects\"",
            "permissions = []",
            true,
        ),
        PluginKind::SidecarTool => (
            "entry = \"bin/my_tool.exe\"",
            "permissions = [\"read_scene\", \"write_scene_layers\", \"subprocess\"]",
            false,
        ),
        PluginKind::TemplatePack => (
            "entry = \"templates\"",
            "permissions = []",
            false,
        ),
        PluginKind::ScriptPack => (
            "entry = \"scripts\"",
            "permissions = []",
            false,
        ),
        PluginKind::FontPack => (
            "entry = \"fonts\"",
            "permissions = []",
            false,
        ),
    };

    let manifest_toml = format!(
        r#"id = "{id}"
name = "{name}"
version = "0.1.0"
api_version = {PLUGIN_API_VERSION}
kind = "{}"
description = "Describe what this plugin adds to Mosyn Studio."
author = "{author}"
license = "MIT"
{entry_line}
{permissions}
capabilities = []
tags = []
"#,
        match kind {
            PluginKind::Effect => "effect",
            PluginKind::TemplatePack => "template_pack",
            PluginKind::SidecarTool => "sidecar_tool",
            PluginKind::ScriptPack => "script_pack",
            PluginKind::FontPack => "font_pack",
        }
    );

    let manifest_path = target_dir.join(PLUGIN_MANIFEST_FILE);
    fs::write(&manifest_path, manifest_toml).map_err(|source| PluginError::Io {
        path: manifest_path,
        source,
    })?;

    if extra_files {
        let eff_dir = target_dir.join("effects");
        fs::create_dir_all(&eff_dir).map_err(|source| PluginError::Io {
            path: eff_dir.clone(),
            source,
        })?;
        let shader_id = format!(
            "plugin_{}",
            id.replace(['.', '-'], "_")
        );
        let eff_toml = format!(
            r#"id = "{shader_id}"
name = "{name}"
description = "Custom WGSL effect contributed as a Mosyn Studio plugin."
category = "color"
tags = ["plugin", "custom"]
effect_type = "shader"

[[params]]
id = "intensity"
label = "Intensity"
data_type = "float"
control = {{ control = "slider", slider_type = "percent", min = 0.0, max = 1.0, step = 0.01 }}
default_value = {{ kind = "float", value = {{ value = 0.5 }} }}

[[passes]]
name = "main_pass"
shader_id = "{shader_id}"
reads_previous = true
"#
        );
        let eff_wgsl = r#"struct EffectUniforms {
    resolution_time: vec4<f32>,
    p0: vec4<f32>,
    p1: vec4<f32>,
    p2: vec4<f32>,
    p3: vec4<f32>,
    color0: vec4<f32>,
    color1: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: EffectUniforms;
@group(0) @binding(1) var input_tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> VsOut {
    var pos = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    let p = pos[vid];
    return VsOut(vec4<f32>(p, 0.0, 1.0), vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5));
}

@fragment
fn fs_effect(in: VsOut) -> @location(0) vec4<f32> {
    let px = textureSample(input_tex, samp, in.uv);
    let a = clamp(px.a, 0.0, 1.0);
    if (a <= 1e-6) {
        return vec4<f32>(0.0);
    }
    let amount = clamp(u.p0.x, 0.0, 1.0);
    let src_rgb = px.rgb / a;
    let luma = dot(src_rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let sepia = vec3<f32>(luma * 1.08, luma * 0.94, luma * 0.76);
    let rgb = mix(src_rgb, sepia, amount);
    return vec4<f32>(rgb * a, a);
}
"#;
        fs::write(eff_dir.join(format!("{shader_id}.toml")), eff_toml).map_err(|source| {
            PluginError::Io {
                path: eff_dir.join(format!("{shader_id}.toml")),
                source,
            }
        })?;
        fs::write(eff_dir.join(format!("{shader_id}.wgsl")), eff_wgsl).map_err(|source| {
            PluginError::Io {
                path: eff_dir.join(format!("{shader_id}.wgsl")),
                source,
            }
        })?;
    }

    let readme = format!(
        "# {name}\n\nMosyn Studio Plugin (`{id}`, API v{PLUGIN_API_VERSION}).\n\n\
         Test locally via **Plugins -> Installed -> Install from Folder...** in Mosyn Studio.\n\
         See `docs/PLUGIN_STANDARD.md` for full manifest, protocol, and Store submission guidelines.\n"
    );
    fs::write(target_dir.join("README.md"), readme).map_err(|source| PluginError::Io {
        path: target_dir.join("README.md"),
        source,
    })?;

    Ok(())
}
