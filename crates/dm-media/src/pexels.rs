//! Bring-Your-Own-Key (BYOK) Pexels API client & atomic local media cache.
//!
//! Offline-first contract:
//! - Zero network calls occur automatically; callers invoke [`search_pexels`] and downloads only
//!   in response to explicit user actions.
//! - API keys are never hardcoded and never included in error messages or logs.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const PEXELS_PHOTOS_ENDPOINT: &str = "https://api.pexels.com/v1/search";
pub const PEXELS_VIDEOS_ENDPOINT: &str = "https://api.pexels.com/videos/search";
pub const PEXELS_DEFAULT_PER_PAGE: u32 = 12;

/// Maximum allowed thumbnail payload size (8 MiB).
const MAX_THUMBNAIL_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PexelsMediaKind {
    #[default]
    Photos,
    Videos,
}

impl PexelsMediaKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Photos => "Photos",
            Self::Videos => "Videos",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PexelsItem {
    pub id: u64,
    pub kind: PexelsMediaKind,
    pub title: String,
    pub creator: String,
    pub page_url: String,
    pub width: u32,
    pub height: u32,
    pub duration_sec: Option<u32>,
    pub thumbnail_url: String,
    pub download_url: String,
    pub file_ext: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PexelsSearchResult {
    pub items: Vec<PexelsItem>,
    pub page: u32,
    pub per_page: u32,
    pub total_results: u64,
    pub has_next: bool,
}

/// Structured Pexels API / download errors (never expose the user's API key).
#[derive(Debug, Error)]
pub enum PexelsError {
    #[error("Pexels API key is missing. Add your key in Settings first.")]
    MissingApiKey,

    #[error("Search query is empty.")]
    EmptyQuery,

    #[error("Invalid Pexels API key (HTTP 401). Please check your key in Settings.")]
    Unauthorized,

    #[error("Pexels API rate limit reached (HTTP 429). Please wait and try again.")]
    RateLimited,

    #[error("Pexels request failed with HTTP {0}.")]
    HttpStatus(u16),

    #[error("Network error or timeout: {0}")]
    Network(String),

    #[error("Failed to parse Pexels response: {0}")]
    Parse(String),

    #[error("Download cancelled.")]
    Cancelled,

    #[error("Local cache I/O error: {0}")]
    Io(String),
}

// ============================================================================
// Cache path resolution (`%LOCALAPPDATA%\Mosyn\media_cache\pexels\`)
// ============================================================================

/// Builds `<local_app_root>/media_cache/pexels`.
pub fn pexels_cache_dir_from_root(local_app_root: &Path) -> PathBuf {
    local_app_root.join("media_cache").join("pexels")
}

/// Resolves the platform-standard Pexels cache directory via `directories::ProjectDirs`.
/// On Windows this resolves to `%LOCALAPPDATA%\Mosyn\media_cache\pexels\`.
pub fn resolve_pexels_cache_dir() -> Result<PathBuf, PexelsError> {
    let dirs = ProjectDirs::from("studio", "", "Mosyn")
        .ok_or_else(|| PexelsError::Io("unable to resolve platform local app directory".to_string()))?;
    // `data_local_dir()` is `%LOCALAPPDATA%\Mosyn\data`; its parent is `%LOCALAPPDATA%\Mosyn`.
    let root = dirs
        .data_local_dir()
        .parent()
        .unwrap_or_else(|| dirs.data_local_dir());
    Ok(pexels_cache_dir_from_root(root))
}

/// Returns the deterministic local cache path for a Pexels photo or video item.
pub fn cached_item_path(cache_dir: &Path, item: &PexelsItem) -> PathBuf {
    let prefix = match item.kind {
        PexelsMediaKind::Photos => "photo",
        PexelsMediaKind::Videos => "video",
    };
    let clean_ext = sanitize_ext(&item.file_ext, item.kind);
    cache_dir.join(format!("{prefix}_{}.{clean_ext}", item.id))
}

fn sanitize_ext(raw: &str, kind: PexelsMediaKind) -> String {
    let lower: String = raw
        .trim()
        .trim_start_matches('.')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if lower.is_empty() {
        return match kind {
            PexelsMediaKind::Photos => "jpg".to_string(),
            PexelsMediaKind::Videos => "mp4".to_string(),
        };
    }
    lower
}

// ============================================================================
// Pure JSON response parsing (testable offline)
// ============================================================================

#[derive(Deserialize)]
struct RawPhotoSearch {
    #[serde(default)]
    page: u32,
    #[serde(default)]
    per_page: u32,
    #[serde(default)]
    total_results: u64,
    #[serde(default)]
    next_page: Option<String>,
    #[serde(default)]
    photos: Vec<RawPhoto>,
}

#[derive(Deserialize)]
struct RawPhoto {
    id: u64,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default)]
    url: String,
    #[serde(default)]
    photographer: String,
    #[serde(default)]
    alt: String,
    src: RawPhotoSrc,
}

#[derive(Deserialize)]
struct RawPhotoSrc {
    #[serde(default)]
    original: String,
    #[serde(default)]
    large2x: String,
    #[serde(default)]
    large: String,
    #[serde(default)]
    medium: String,
}

#[derive(Deserialize)]
struct RawVideoSearch {
    #[serde(default)]
    page: u32,
    #[serde(default)]
    per_page: u32,
    #[serde(default)]
    total_results: u64,
    #[serde(default)]
    next_page: Option<String>,
    #[serde(default)]
    videos: Vec<RawVideo>,
}

#[derive(Deserialize)]
struct RawVideo {
    id: u64,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default)]
    duration: u32,
    #[serde(default)]
    url: String,
    #[serde(default)]
    image: String,
    user: Option<RawVideoUser>,
    #[serde(default)]
    video_files: Vec<RawVideoFile>,
}

#[derive(Deserialize)]
struct RawVideoUser {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawVideoFile {
    #[serde(default)]
    pub quality: String,
    #[serde(default)]
    pub file_type: String,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub link: String,
}

/// Parses a Pexels `v1/search` photo JSON payload into [`PexelsSearchResult`].
pub fn parse_photos_response(json: &str) -> Result<PexelsSearchResult, PexelsError> {
    let raw: RawPhotoSearch =
        serde_json::from_str(json).map_err(|e| PexelsError::Parse(e.to_string()))?;
    let mut items = Vec::with_capacity(raw.photos.len());
    for p in raw.photos {
        let download_url = first_non_empty(&[&p.src.large2x, &p.src.original, &p.src.large]);
        let thumbnail_url = first_non_empty(&[&p.src.medium, &p.src.large, &download_url]);
        if download_url.is_empty() {
            continue;
        }
        let ext = guess_ext_from_url(&download_url, "jpg");
        let title = if p.alt.trim().is_empty() {
            format!("Photo {}", p.id)
        } else {
            p.alt.trim().to_string()
        };
        let creator = if p.photographer.trim().is_empty() {
            "Unknown".to_string()
        } else {
            p.photographer.trim().to_string()
        };
        items.push(PexelsItem {
            id: p.id,
            kind: PexelsMediaKind::Photos,
            title,
            creator,
            page_url: p.url,
            width: p.width,
            height: p.height,
            duration_sec: None,
            thumbnail_url,
            download_url,
            file_ext: ext,
        });
    }
    Ok(PexelsSearchResult {
        items,
        page: raw.page.max(1),
        per_page: raw.per_page,
        total_results: raw.total_results,
        has_next: raw.next_page.as_deref().is_some_and(|s| !s.trim().is_empty()),
    })
}

/// Selects the lightest suitable MP4 video file, preferring **HD 720p–1080p**
/// (`long_side` in `[720, 1920]`) and avoiding 4K (`> 1920`) as the default.
pub fn select_best_video_file(files: &[RawVideoFile]) -> Option<&RawVideoFile> {
    let mp4s: Vec<&RawVideoFile> = files
        .iter()
        .filter(|f| {
            !f.link.trim().is_empty()
                && (f.file_type.eq_ignore_ascii_case("video/mp4")
                    || f.link.to_ascii_lowercase().contains(".mp4"))
        })
        .collect();
    if mp4s.is_empty() {
        return files.iter().find(|f| !f.link.trim().is_empty());
    }

    let short_side = |f: &RawVideoFile| -> u32 {
        match (f.width, f.height) {
            (Some(w), Some(h)) if w > 0 && h > 0 => w.min(h),
            (Some(w), _) => w,
            (_, Some(h)) => h,
            _ => 0,
        }
    };
    let long_side = |f: &RawVideoFile| -> u32 {
        match (f.width, f.height) {
            (Some(w), Some(h)) if w > 0 && h > 0 => w.max(h),
            (Some(w), _) => w,
            (_, Some(h)) => h,
            _ => 0,
        }
    };

    // Tier 1: Prefer crisp 720p-1080p (avoiding 4K > 1920 long side), closest to 1080p/720p.
    if let Some(best_hd) = mp4s
        .iter()
        .copied()
        .filter(|f| {
            let ls = long_side(f);
            let ss = short_side(f);
            (720..=1920).contains(&ls) && ss <= 1080
        })
        .max_by_key(|f| (short_side(f).min(1080), long_side(f).min(1920)))
    {
        return Some(best_hd);
    }

    // Tier 2: Highest SD/sub-HD MP4 under 720p (still much lighter than 4K).
    if let Some(best_sd) = mp4s
        .iter()
        .copied()
        .filter(|f| long_side(f) > 0 && long_side(f) < 720)
        .max_by_key(|f| long_side(f))
    {
        return Some(best_sd);
    }

    // Tier 3: Fallback to the smallest MP4 (even if only 4K is provided).
    mp4s.into_iter().min_by_key(|f| {
        let ls = long_side(f);
        if ls == 0 {
            u32::MAX
        } else {
            ls
        }
    })
}

/// Parses a Pexels `videos/search` JSON payload into [`PexelsSearchResult`].
pub fn parse_videos_response(json: &str) -> Result<PexelsSearchResult, PexelsError> {
    let raw: RawVideoSearch =
        serde_json::from_str(json).map_err(|e| PexelsError::Parse(e.to_string()))?;
    let mut items = Vec::with_capacity(raw.videos.len());
    for v in raw.videos {
        let Some(chosen) = select_best_video_file(&v.video_files) else {
            continue;
        };
        let creator = v
            .user
            .as_ref()
            .map(|u| u.name.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("Unknown")
            .to_string();
        let width = chosen.width.unwrap_or(v.width);
        let height = chosen.height.unwrap_or(v.height);
        items.push(PexelsItem {
            id: v.id,
            kind: PexelsMediaKind::Videos,
            title: format!("Video {} ({}x{})", v.id, width, height),
            creator,
            page_url: v.url,
            width,
            height,
            duration_sec: Some(v.duration),
            thumbnail_url: v.image,
            download_url: chosen.link.clone(),
            file_ext: "mp4".to_string(),
        });
    }
    Ok(PexelsSearchResult {
        items,
        page: raw.page.max(1),
        per_page: raw.per_page,
        total_results: raw.total_results,
        has_next: raw.next_page.as_deref().is_some_and(|s| !s.trim().is_empty()),
    })
}

fn first_non_empty(candidates: &[&str]) -> String {
    candidates
        .iter()
        .map(|s| s.trim())
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .to_string()
}

fn guess_ext_from_url(url: &str, default_ext: &str) -> String {
    let path_part = url.split('?').next().unwrap_or(url);
    if let Some((_, tail)) = path_part.rsplit_once('.') {
        let ext = tail.to_ascii_lowercase();
        if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp" | "mp4") {
            return if ext == "jpeg" {
                "jpg".to_string()
            } else {
                ext
            };
        }
    }
    default_ext.to_string()
}

/// Minimal RFC 3986 percent-encoder for query parameters (avoids pulling a full `url` crate).
fn encode_query_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            other => {
                out.push('%');
                out.push_str(&format!("{other:02X}"));
            }
        }
    }
    out
}

// ============================================================================
// Network calls (sync, intended to run on background threads via `mpsc`)
// ============================================================================

fn build_agent(timeout_secs: u64) -> ureq::Agent {
    let cfg = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .build();
    cfg.new_agent()
}

fn map_status_error(status: u16) -> PexelsError {
    match status {
        401 | 403 => PexelsError::Unauthorized,
        429 => PexelsError::RateLimited,
        other => PexelsError::HttpStatus(other),
    }
}

/// Executes a Pexels photo or video search. Never logs or returns the API key.
pub fn search_pexels(
    api_key: &str,
    kind: PexelsMediaKind,
    query: &str,
    page: u32,
    per_page: u32,
) -> Result<PexelsSearchResult, PexelsError> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err(PexelsError::MissingApiKey);
    }
    let q = query.trim();
    if q.is_empty() {
        return Err(PexelsError::EmptyQuery);
    }

    let base = match kind {
        PexelsMediaKind::Photos => PEXELS_PHOTOS_ENDPOINT,
        PexelsMediaKind::Videos => PEXELS_VIDEOS_ENDPOINT,
    };
    let page = page.max(1);
    let per_page = per_page.clamp(1, 40);
    let url = format!(
        "{base}?query={}&page={page}&per_page={per_page}",
        encode_query_component(q)
    );

    let agent = build_agent(20);
    let mut resp = agent
        .get(&url)
        .header("Authorization", key)
        .header("User-Agent", "MosynStudio/1.1")
        .call()
        .map_err(|e| PexelsError::Network(e.to_string()))?;

    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(map_status_error(status));
    }

    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| PexelsError::Network(e.to_string()))?;

    match kind {
        PexelsMediaKind::Photos => parse_photos_response(&body),
        PexelsMediaKind::Videos => parse_videos_response(&body),
    }
}

/// Fetches small binary payloads (e.g., thumbnails) with a strict size limit.
pub fn fetch_bytes(url: &str, max_bytes: usize) -> Result<Vec<u8>, PexelsError> {
    let limit = max_bytes.min(MAX_THUMBNAIL_BYTES).max(1024);
    let agent = build_agent(15);
    let mut resp = agent
        .get(url)
        .header("User-Agent", "MosynStudio/1.1")
        .call()
        .map_err(|e| PexelsError::Network(e.to_string()))?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(map_status_error(status));
    }

    let mut reader = resp.body_mut().as_reader().take((limit + 1) as u64);
    let mut buf = Vec::new();
    reader
        .read_to_end(&mut buf)
        .map_err(|e| PexelsError::Network(e.to_string()))?;
    if buf.len() > limit {
        return Err(PexelsError::Io("remote asset exceeded size limit".to_string()));
    }
    Ok(buf)
}

/// Downloads `url` atomically to `dest_path` by streaming into `<dest_path>.part`,
/// syncing to disk, and renaming over `dest_path`. Removes `.part` on cancel or failure.
pub fn download_to_cache_atomic(
    url: &str,
    dest_path: &Path,
    cancel: &AtomicBool,
    on_progress: impl Fn(f32),
) -> Result<PathBuf, PexelsError> {
    if cancel.load(Ordering::Acquire) {
        return Err(PexelsError::Cancelled);
    }

    let parent = dest_path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| PexelsError::Io(e.to_string()))?;

    let part_name = format!(
        "{}.part",
        dest_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("download")
    );
    let part_path = parent.join(part_name);

    let agent = build_agent(180);
    let mut resp = agent
        .get(url)
        .header("User-Agent", "MosynStudio/1.1")
        .call()
        .map_err(|e| PexelsError::Network(e.to_string()))?;

    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(map_status_error(status));
    }

    let total_bytes = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&n| n > 0);

    let result = (|| -> Result<(), PexelsError> {
        let mut file = File::create(&part_path).map_err(|e| PexelsError::Io(e.to_string()))?;
        let mut reader = resp.body_mut().as_reader();
        let mut buf = [0_u8; 64 * 1024];
        let mut downloaded = 0_u64;

        loop {
            if cancel.load(Ordering::Acquire) {
                return Err(PexelsError::Cancelled);
            }
            let n = reader
                .read(&mut buf)
                .map_err(|e| PexelsError::Network(e.to_string()))?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])
                .map_err(|e| PexelsError::Io(e.to_string()))?;
            downloaded += n as u64;
            if let Some(total) = total_bytes {
                on_progress((downloaded as f32 / total as f32).clamp(0.0, 1.0));
            } else {
                on_progress(-1.0);
            }
        }

        file.sync_all().map_err(|e| PexelsError::Io(e.to_string()))?;
        drop(file);
        fs::rename(&part_path, dest_path).map_err(|e| PexelsError::Io(e.to_string()))?;
        on_progress(1.0);
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&part_path);
    }
    result.map(|()| dest_path.to_path_buf())
}
