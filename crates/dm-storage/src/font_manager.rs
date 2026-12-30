//! Pure-Rust local Font Manager, safe `.ttf`/`.otf` validator, OS font discovery,
//! and `.dmproj` portable font bundling helpers.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use dm_core::{Scene, SceneElementType};
use serde::{Deserialize, Serialize};

use crate::atomic::{atomic_write_bytes, sanitize_relative_path};
use crate::error::StorageError;

pub const BUNDLED_FONTS_PREFIX: &str = "fonts/";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FontCategory {
    #[default]
    Sans,
    Display,
    Serif,
    Script,
    Mono,
    Imported,
    System,
}

impl FontCategory {
    pub const BUILTIN_CATEGORIES: [Self; 5] = [
        Self::Sans,
        Self::Display,
        Self::Serif,
        Self::Script,
        Self::Mono,
    ];

    pub const fn dir_name(self) -> &'static str {
        match self {
            Self::Sans => "sans",
            Self::Display => "display",
            Self::Serif => "serif",
            Self::Script => "script",
            Self::Mono => "mono",
            Self::Imported => "imported",
            Self::System => "system",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Sans => "Sans",
            Self::Display => "Display",
            Self::Serif => "Serif",
            Self::Script => "Script",
            Self::Mono => "Mono",
            Self::Imported => "Imported",
            Self::System => "System",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FontEntry {
    pub id: String,
    pub family: String,
    pub style: String,
    pub file_name: String,
    pub path: PathBuf,
    pub is_imported: bool,
    #[serde(default)]
    pub is_builtin: bool,
    #[serde(default)]
    pub category: FontCategory,
}

impl FontEntry {
    pub fn display_label(&self) -> String {
        if self.style.eq_ignore_ascii_case("Regular") || self.style.is_empty() {
            self.family.clone()
        } else {
            format!("{} — {}", self.family, self.style)
        }
    }
}

/// Validates SFNT/TTF/OTF font bytes safely without panicking on corrupt/truncated inputs.
/// Returns `(family_name, style_name)` derived from the font's `name` table when present.
pub fn validate_font_bytes(bytes: &[u8]) -> Result<(String, String), StorageError> {
    if bytes.len() < 12 {
        return Err(StorageError::MigrationFailed {
            from: 0,
            to: 0,
            reason: "File too small to be a valid TTF/OTF font".to_string(),
        });
    }

    let sig = [bytes[0], bytes[1], bytes[2], bytes[3]];
    let is_valid_sfnt = matches!(
        sig,
        [0x00, 0x01, 0x00, 0x00] // TrueType
            | [b'O', b'T', b'T', b'O'] // OpenType CFF
            | [b't', b'r', b'u', b'e'] // Apple TrueType
            | [b't', b't', b'c', b'f'] // TrueType Collection
    );
    if !is_valid_sfnt {
        return Err(StorageError::MigrationFailed {
            from: 0,
            to: 0,
            reason: "Unsupported or invalid font header (expected TTF/OTF)".to_string(),
        });
    }

    // Handle TTC header minimally: validate collection count & first font offset.
    let sfnt_offset = if sig == *b"ttcf" {
        if bytes.len() < 16 {
            return Err(StorageError::MigrationFailed {
                from: 0,
                to: 0,
                reason: "Truncated TTC font collection header".to_string(),
            });
        }
        let num_fonts = read_u32_be(bytes, 8).unwrap_or(0);
        if num_fonts == 0 {
            return Err(StorageError::MigrationFailed {
                from: 0,
                to: 0,
                reason: "Empty TTC font collection".to_string(),
            });
        }
        read_u32_be(bytes, 12).unwrap_or(0) as usize
    } else {
        0
    };

    if sfnt_offset + 12 > bytes.len() {
        return Err(StorageError::MigrationFailed {
            from: 0,
            to: 0,
            reason: "Corrupt font table offset".to_string(),
        });
    }

    let num_tables = read_u16_be(bytes, sfnt_offset + 4).unwrap_or(0) as usize;
    if num_tables == 0 || sfnt_offset + 12 + num_tables * 16 > bytes.len() {
        return Err(StorageError::MigrationFailed {
            from: 0,
            to: 0,
            reason: "Invalid SFNT table directory".to_string(),
        });
    }

    // Locate `name` table to read Family (id 1) and Subfamily/Style (id 2).
    let mut name_table: Option<(usize, usize)> = None;
    for i in 0..num_tables {
        let entry_off = sfnt_offset + 12 + i * 16;
        let tag = &bytes[entry_off..entry_off + 4];
        if tag == b"name" {
            let t_off = read_u32_be(bytes, entry_off + 8).unwrap_or(0) as usize;
            let t_len = read_u32_be(bytes, entry_off + 12).unwrap_or(0) as usize;
            if t_off.checked_add(t_len).is_some_and(|end| end <= bytes.len()) {
                name_table = Some((t_off, t_len));
            }
            break;
        }
    }

    let mut family = String::new();
    let mut style = String::new();
    if let Some((t_off, t_len)) = name_table {
        if let Some((f, s)) = parse_name_table(&bytes[t_off..t_off + t_len]) {
            family = f;
            style = s;
        }
    }

    if style.is_empty() {
        style = "Regular".to_string();
    }
    Ok((family, style))
}

fn parse_name_table(table: &[u8]) -> Option<(String, String)> {
    if table.len() < 6 {
        return None;
    }
    let count = read_u16_be(table, 2)? as usize;
    let str_offset = read_u16_be(table, 4)? as usize;
    if 6 + count * 12 > table.len() || str_offset > table.len() {
        return None;
    }

    let mut family = String::new();
    let mut style = String::new();
    let mut pref_family = String::new();
    let mut pref_style = String::new();

    for i in 0..count {
        let rec = 6 + i * 12;
        let platform_id = read_u16_be(table, rec)?;
        let _encoding_id = read_u16_be(table, rec + 2)?;
        let name_id = read_u16_be(table, rec + 6)?;
        let length = read_u16_be(table, rec + 8)? as usize;
        let off = read_u16_be(table, rec + 10)? as usize;

        if !matches!(name_id, 1 | 2 | 16 | 17) {
            continue;
        }
        let start = str_offset.checked_add(off)?;
        let end = start.checked_add(length)?;
        if end > table.len() {
            continue;
        }
        let raw = &table[start..end];
        let decoded = if platform_id == 3 || platform_id == 0 {
            decode_utf16_be(raw)
        } else {
            String::from_utf8_lossy(raw).to_string()
        };
        let cleaned = decoded.trim().trim_matches('\0').to_string();
        if cleaned.is_empty() {
            continue;
        }
        match name_id {
            1 if family.is_empty() || platform_id == 3 => family = cleaned,
            2 if style.is_empty() || platform_id == 3 => style = cleaned,
            16 if pref_family.is_empty() || platform_id == 3 => pref_family = cleaned,
            17 if pref_style.is_empty() || platform_id == 3 => pref_style = cleaned,
            _ => {}
        }
    }

    let final_family = if !pref_family.is_empty() {
        pref_family
    } else {
        family
    };
    let final_style = if !pref_style.is_empty() {
        pref_style
    } else {
        style
    };
    Some((final_family, final_style))
}

fn decode_utf16_be(bytes: &[u8]) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.chunks_exact(2) {
        units.push(u16::from_be_bytes([chunk[0], chunk[1]]));
    }
    String::from_utf16_lossy(&units)
}

fn read_u16_be(bytes: &[u8], off: usize) -> Option<u16> {
    let b = bytes.get(off..off + 2)?;
    Some(u16::from_be_bytes([b[0], b[1]]))
}

fn read_u32_be(bytes: &[u8], off: usize) -> Option<u32> {
    let b = bytes.get(off..off + 4)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn fallback_family_from_filename(file_name: &str) -> String {
    Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Custom Font")
        .replace(['_', '-'], " ")
}

fn is_supported_font_ext(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("ttf" | "otf")
    )
}

/// Manages local imported fonts (`fonts_dir`), curated built-in fonts (`assets/fonts/<category>/`),
/// and discovered OS system fonts.
#[derive(Debug, Clone)]
pub struct FontManager {
    pub fonts_dir: PathBuf,
    pub builtin_dir: Option<PathBuf>,
    pub builtin: Vec<FontEntry>,
    pub imported: Vec<FontEntry>,
    pub system: Vec<FontEntry>,
}

impl FontManager {
    /// Initializes a `FontManager`, loading imported fonts and discovering OS system fonts.
    pub fn load(fonts_dir: impl Into<PathBuf>) -> Self {
        let dir = fonts_dir.into();
        let _ = fs::create_dir_all(&dir);
        let mut mgr = Self {
            fonts_dir: dir,
            builtin_dir: None,
            builtin: Vec::new(),
            imported: Vec::new(),
            system: Vec::new(),
        };
        mgr.rescan_imported();
        mgr.rescan_system();
        mgr
    }

    /// Loads curated OFL fonts from `<dir>/<category>/` (`sans`, `display`, `serif`, `script`, `mono`).
    /// Explicitly ignores root files such as `lucide.ttf`.
    pub fn load_builtin_from_dir(&mut self, dir: &Path) -> usize {
        self.builtin.clear();
        if !dir.is_dir() {
            self.builtin_dir = None;
            return 0;
        }
        self.builtin_dir = Some(dir.to_path_buf());
        for cat in FontCategory::BUILTIN_CATEGORIES {
            let sub = dir.join(cat.dir_name());
            if !sub.is_dir() {
                continue;
            }
            let Ok(rd) = fs::read_dir(&sub) else {
                continue;
            };
            for entry in rd.flatten() {
                let path = entry.path();
                if !path.is_file() || !is_supported_font_ext(&path) {
                    continue;
                }
                if let Ok((fam, style)) = read_font_metadata_from_file(&path) {
                    let file_name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("font.ttf")
                        .to_string();
                    let family = if fam.is_empty() {
                        fallback_family_from_filename(&file_name)
                    } else {
                        fam
                    };
                    self.builtin.push(FontEntry {
                        id: format!("builtin:{}:{file_name}", cat.dir_name()),
                        family,
                        style,
                        file_name,
                        path,
                        is_imported: false,
                        is_builtin: true,
                        category: cat,
                    });
                }
            }
        }
        self.builtin
            .sort_by(|a, b| a.family.to_lowercase().cmp(&b.family.to_lowercase()).then(a.style.cmp(&b.style)));
        self.builtin.len()
    }

    pub fn rescan_imported(&mut self) {
        self.imported.clear();
        let Ok(rd) = fs::read_dir(&self.fonts_dir) else {
            return;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_file() || !is_supported_font_ext(&path) {
                continue;
            }
            if let Ok(bytes) = fs::read(&path) {
                if let Ok((fam, style)) = validate_font_bytes(&bytes) {
                    let file_name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("font.ttf")
                        .to_string();
                    let family = if fam.is_empty() {
                        fallback_family_from_filename(&file_name)
                    } else {
                        fam
                    };
                    self.imported.push(FontEntry {
                        id: format!("imported:{file_name}"),
                        family,
                        style,
                        file_name,
                        path,
                        is_imported: true,
                        is_builtin: false,
                        category: FontCategory::Imported,
                    });
                }
            }
        }
        self.imported
            .sort_by(|a, b| a.family.to_lowercase().cmp(&b.family.to_lowercase()).then(a.style.cmp(&b.style)));
    }

    pub fn rescan_system(&mut self) {
        self.system.clear();
        let candidates: Vec<PathBuf> = if cfg!(target_os = "windows") {
            let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
            vec![PathBuf::from(win).join("Fonts")]
        } else if cfg!(target_os = "macos") {
            vec![
                PathBuf::from("/System/Library/Fonts"),
                PathBuf::from("/Library/Fonts"),
            ]
        } else {
            vec![
                PathBuf::from("/usr/share/fonts"),
                PathBuf::from("/usr/local/share/fonts"),
            ]
        };

        let max_system_fonts = 180_usize;
        for root in candidates {
            if !root.is_dir() {
                continue;
            }
            collect_system_fonts_recursive(&root, &mut self.system, max_system_fonts);
            if self.system.len() >= max_system_fonts {
                break;
            }
        }
        self.system
            .sort_by(|a, b| a.family.to_lowercase().cmp(&b.family.to_lowercase()).then(a.style.cmp(&b.style)));
    }

    /// Validates and imports a `.ttf`/`.otf` file from disk into the permanent local `fonts/` directory.
    pub fn import_font(&mut self, src: &Path) -> Result<FontEntry, StorageError> {
        if !is_supported_font_ext(src) {
            return Err(StorageError::MigrationFailed {
                from: 0,
                to: 0,
                reason: "Only .ttf and .otf font files are supported".to_string(),
            });
        }
        let bytes = fs::read(src).map_err(|source| StorageError::Io {
            path: src.to_path_buf(),
            source,
        })?;
        let file_name = src
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| StorageError::UnsafePath(src.display().to_string()))?;
        self.import_font_bytes(file_name, &bytes)
    }

    /// Validates raw font bytes and writes them atomically into `fonts_dir`.
    pub fn import_font_bytes(
        &mut self,
        raw_file_name: &str,
        bytes: &[u8],
    ) -> Result<FontEntry, StorageError> {
        let safe_rel = sanitize_relative_path(raw_file_name)?;
        let file_name = safe_rel
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| StorageError::UnsafePath(raw_file_name.to_string()))?
            .to_string();
        if !is_supported_font_ext(Path::new(&file_name)) {
            return Err(StorageError::MigrationFailed {
                from: 0,
                to: 0,
                reason: "Font file must have .ttf or .otf extension".to_string(),
            });
        }
        let (fam, style) = validate_font_bytes(bytes)?;
        let dest = self.fonts_dir.join(&file_name);
        atomic_write_bytes(&dest, bytes)?;

        let family = if fam.is_empty() {
            fallback_family_from_filename(&file_name)
        } else {
            fam
        };
        let entry = FontEntry {
            id: format!("imported:{file_name}"),
            family,
            style,
            file_name,
            path: dest,
            is_imported: true,
            is_builtin: false,
            category: FontCategory::Imported,
        };
        self.imported.retain(|f| f.id != entry.id);
        self.imported.push(entry.clone());
        self.imported
            .sort_by(|a, b| a.family.to_lowercase().cmp(&b.family.to_lowercase()).then(a.style.cmp(&b.style)));
        Ok(entry)
    }

    /// Deletes an imported font permanently from `fonts_dir`. System fonts cannot be deleted.
    pub fn delete_imported(&mut self, id: &str) -> Result<(), StorageError> {
        let Some(pos) = self.imported.iter().position(|f| f.id == id && f.is_imported) else {
            return Err(StorageError::MissingEntry(id.to_string()));
        };
        let removed = self.imported.remove(pos);
        if removed.path.exists() {
            fs::remove_file(&removed.path).map_err(|source| StorageError::Io {
                path: removed.path,
                source,
            })?;
        }
        Ok(())
    }

    pub fn read_font_bytes(&self, entry: &FontEntry) -> Result<Vec<u8>, StorageError> {
        fs::read(&entry.path).map_err(|source| StorageError::Io {
            path: entry.path.clone(),
            source,
        })
    }

    /// Finds the best matching font by `family` and `style`, checking imported -> built-in -> system.
    pub fn find_font(&self, family: &str, style: &str) -> Option<&FontEntry> {
        let fam_l = family.to_lowercase();
        let st_l = style.to_lowercase();
        let all = self
            .imported
            .iter()
            .chain(self.builtin.iter())
            .chain(self.system.iter());

        // 1. Exact family + style
        if let Some(exact) = all
            .clone()
            .find(|f| f.family.to_lowercase() == fam_l && f.style.to_lowercase() == st_l)
        {
            return Some(exact);
        }
        // 2. Same family + Regular
        if let Some(reg) = all
            .clone()
            .find(|f| f.family.to_lowercase() == fam_l && f.style.eq_ignore_ascii_case("Regular"))
        {
            return Some(reg);
        }
        // 3. Any style in same family
        if let Some(any_fam) = all.clone().find(|f| f.family.to_lowercase() == fam_l) {
            return Some(any_fam);
        }
        // 4. Clean fallback (Inter / first built-in / Segoe UI / Arial)
        self.builtin
            .iter()
            .find(|f| f.family.eq_ignore_ascii_case("Inter") && f.style.eq_ignore_ascii_case("Regular"))
            .or_else(|| self.builtin.first())
            .or_else(|| {
                self.system
                    .iter()
                    .find(|f| f.family.eq_ignore_ascii_case("Segoe UI") && f.style.eq_ignore_ascii_case("Regular"))
            })
            .or_else(|| self.system.iter().find(|f| f.family.eq_ignore_ascii_case("Arial") && f.style.eq_ignore_ascii_case("Regular")))
            .or_else(|| self.imported.first())
            .or_else(|| self.system.first())
    }

    /// Returns unique styles available for the given font family.
    pub fn styles_for_family(&self, family: &str) -> Vec<String> {
        let fam_l = family.to_lowercase();
        let mut styles: Vec<String> = self
            .imported
            .iter()
            .chain(self.builtin.iter())
            .chain(self.system.iter())
            .filter(|f| f.family.to_lowercase() == fam_l)
            .map(|f| f.style.clone())
            .collect();
        styles.sort();
        styles.dedup();
        if styles.is_empty() {
            styles.push("Regular".to_string());
        }
        styles
    }

    /// Returns all fonts matching `id` across imported, built-in, and system libraries.
    pub fn find_by_id(&self, id: &str) -> Option<&FontEntry> {
        self.imported
            .iter()
            .chain(self.builtin.iter())
            .chain(self.system.iter())
            .find(|f| f.id == id)
    }

    /// Searches imported and system fonts separately by family, style, or filename.
    pub fn search(&self, query: &str) -> (Vec<&FontEntry>, Vec<&FontEntry>) {
        let q = query.trim().to_lowercase();
        let matches = |f: &&FontEntry| {
            q.is_empty()
                || f.family.to_lowercase().contains(&q)
                || f.style.to_lowercase().contains(&q)
                || f.file_name.to_lowercase().contains(&q)
        };
        let imp: Vec<&FontEntry> = self.imported.iter().filter(matches).collect();
        let sys: Vec<&FontEntry> = self.system.iter().filter(matches).collect();
        (imp, sys)
    }
}

fn collect_system_fonts_recursive(dir: &Path, out: &mut Vec<FontEntry>, limit: usize) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        if out.len() >= limit {
            return;
        }
        let path = entry.path();
        if path.is_dir() {
            collect_system_fonts_recursive(&path, out, limit);
        } else if path.is_file() && is_supported_font_ext(&path) {
            // Seek-based header + `name` table read so scanning OS fonts stays instant (<10 ms).
            if let Ok((fam, style)) = read_font_metadata_from_file(&path) {
                let file_name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("font.ttf")
                    .to_string();
                let family = if fam.is_empty() {
                    fallback_family_from_filename(&file_name)
                } else {
                    fam
                };
                out.push(FontEntry {
                    id: format!("system:{file_name}"),
                    family,
                    style,
                    file_name,
                    path,
                    is_imported: false,
                    is_builtin: false,
                    category: FontCategory::System,
                });
            }
        }
    }
}

fn read_font_metadata_from_file(path: &Path) -> Result<(String, String), StorageError> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = fs::File::open(path).map_err(|source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let mut hdr = [0_u8; 16];
    let n = f.read(&mut hdr).map_err(|source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    if n < 12 {
        return Err(StorageError::MigrationFailed {
            from: 0,
            to: 0,
            reason: "Too small".to_string(),
        });
    }
    let sig = [hdr[0], hdr[1], hdr[2], hdr[3]];
    if !matches!(
        sig,
        [0x00, 0x01, 0x00, 0x00] | [b'O', b'T', b'T', b'O'] | [b't', b'r', b'u', b'e']
    ) {
        return Err(StorageError::MigrationFailed {
            from: 0,
            to: 0,
            reason: "Unsupported header".to_string(),
        });
    }
    let num_tables = read_u16_be(&hdr, 4).unwrap_or(0) as usize;
    if num_tables == 0 || num_tables > 128 {
        return Err(StorageError::MigrationFailed {
            from: 0,
            to: 0,
            reason: "Bad table count".to_string(),
        });
    }
    let dir_bytes_len = num_tables * 16;
    let mut dir = vec![0_u8; dir_bytes_len];
    f.seek(SeekFrom::Start(12)).map_err(|source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    f.read_exact(&mut dir).map_err(|source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let mut name_info: Option<(u64, usize)> = None;
    for i in 0..num_tables {
        let off = i * 16;
        if &dir[off..off + 4] == b"name" {
            let t_off = read_u32_be(&dir, off + 8).unwrap_or(0) as u64;
            let t_len = read_u32_be(&dir, off + 12).unwrap_or(0) as usize;
            if t_len > 0 && t_len <= 512 * 1024 {
                name_info = Some((t_off, t_len));
            }
            break;
        }
    }
    let (mut family, mut style) = (String::new(), String::new());
    if let Some((t_off, t_len)) = name_info {
        let mut buf = vec![0_u8; t_len];
        if f.seek(SeekFrom::Start(t_off)).is_ok() && f.read_exact(&mut buf).is_ok() {
            if let Some((fm, st)) = parse_name_table(&buf) {
                family = fm;
                style = st;
            }
        }
    }
    if style.is_empty() {
        style = "Regular".to_string();
    }
    Ok((family, style))
}

/// Bundles all imported custom and built-in fonts referenced by `Text` layers
/// (recursively traversing `Group`, `Mask Group`, and `Exclude Group` nested scenes)
/// into `assets/fonts/...` so `.dmproj` projects stay portable across machines.
pub fn collect_bundled_fonts(
    scene: &Scene,
    font_manager: &FontManager,
    assets: &mut BTreeMap<String, Vec<u8>>,
) -> usize {
    let mut bundled = 0_usize;
    collect_bundled_fonts_recursive(scene, font_manager, assets, &mut bundled);
    bundled
}

fn collect_bundled_fonts_recursive(
    scene: &Scene,
    font_manager: &FontManager,
    assets: &mut BTreeMap<String, Vec<u8>>,
    bundled: &mut usize,
) {
    for el in &scene.elements {
        if let Some(nested) = el.nested_scene.as_deref() {
            collect_bundled_fonts_recursive(nested, font_manager, assets, bundled);
        }
        if el.element_type != SceneElementType::Text {
            continue;
        }
        let Some(txt) = &el.text else {
            continue;
        };
        if let Some(entry) = font_manager.find_font(&txt.font_family, &txt.font_style) {
            if entry.is_imported || entry.is_builtin {
                let key = format!("{BUNDLED_FONTS_PREFIX}{}", entry.file_name);
                if !assets.contains_key(&key) {
                    if let Ok(bytes) = font_manager.read_font_bytes(entry) {
                        assets.insert(key, bytes);
                        *bundled += 1;
                    }
                }
            }
        }
    }
}

/// Restores bundled custom fonts from `assets/fonts/...` inside a loaded `.dmproj` archive
/// into the user's local `fonts_dir` so they render cleanly immediately.
pub fn restore_bundled_fonts(
    assets: &BTreeMap<String, Vec<u8>>,
    font_manager: &mut FontManager,
) -> usize {
    let mut restored = 0_usize;
    for (key, bytes) in assets {
        if let Some(file_name) = key.strip_prefix(BUNDLED_FONTS_PREFIX) {
            if font_manager.import_font_bytes(file_name, bytes).is_ok() {
                restored += 1;
            }
        }
    }
    restored
}
