use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::MediaError;

/// Windows `CREATE_NO_WINDOW` flag so background FFmpeg/FFprobe calls never flash a console.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Builds a [`Command`] with separate `.arg(...)` calls (no shell interpolation)
/// and hides the console window on Windows.
pub fn hidden_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub fn ffmpeg_available() -> bool {
    hidden_command("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub fn ffprobe_available() -> bool {
    hidden_command("ffprobe")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Result of running [`preflight_ffmpeg`] before starting an export job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FfmpegPreflightReport {
    pub executable: String,
    pub supports_rawvideo: bool,
    pub encoder_name: String,
    pub encoder_available: bool,
}

/// Resolves the active `ffmpeg` executable path from `PATH` (for clear diagnostics).
pub fn find_ffmpeg_executable() -> Option<String> {
    let cmd_name = if cfg!(windows) { "where" } else { "which" };
    let out = hidden_command(cmd_name).arg("ffmpeg").output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_string)
}

/// Verifies FFmpeg executable presence, `rawvideo` demuxer support, and the target encoder
/// before spawning an export pipeline. Returns actionable remediation guidance on failure.
pub fn preflight_ffmpeg(
    format: crate::export::ExportContainer,
) -> Result<FfmpegPreflightReport, MediaError> {
    use crate::export::ExportContainer;

    if !ffmpeg_available() {
        return Err(MediaError::InvalidOutput(
            "FFmpeg executable not found on PATH. Install a full FFmpeg build (e.g. `winget install Gyan.FFmpeg`), restart Mosyn Studio / MosynMCP, and retry.".to_string(),
        ));
    }

    let executable = find_ffmpeg_executable().unwrap_or_else(|| "ffmpeg".to_string());

    let needs_rawvideo = format != ExportContainer::M4aAudio;
    let supports_rawvideo = if needs_rawvideo {
        let out = hidden_command("ffmpeg")
            .arg("-hide_banner")
            .arg("-demuxers")
            .output()?;
        let text = String::from_utf8_lossy(&out.stdout);
        out.status.success() && text.contains("rawvideo")
    } else {
        true
    };
    if !supports_rawvideo {
        return Err(MediaError::InvalidOutput(format!(
            "FFmpeg at '{executable}' does not support 'rawvideo' input demuxing (minimal/stripped build detected). Install a standard full FFmpeg build (e.g. Gyan.FFmpeg) and place it earlier on PATH."
        )));
    }

    let encoder_name = match format {
        ExportContainer::Mp4H264 => "libx264",
        ExportContainer::WebmVp9 => "libvpx-vp9",
        ExportContainer::Gif => "gif",
        ExportContainer::PngSequence => "png",
        ExportContainer::M4aAudio => "aac",
    };

    let enc_out = hidden_command("ffmpeg")
        .arg("-hide_banner")
        .arg("-encoders")
        .output()?;
    let enc_text = String::from_utf8_lossy(&enc_out.stdout);
    let encoder_available = enc_out.status.success()
        && enc_text.lines().any(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            parts.len() >= 2 && parts[1] == encoder_name
        });

    if !encoder_available {
        return Err(MediaError::InvalidOutput(format!(
            "FFmpeg at '{executable}' is missing required encoder '{encoder_name}' for {} export. Install a full FFmpeg build with '{encoder_name}' enabled and retry.",
            format.label()
        )));
    }

    Ok(FfmpegPreflightReport {
        executable,
        supports_rawvideo,
        encoder_name: encoder_name.to_string(),
        encoder_available,
    })
}

/// Probed metadata for an imported media file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaMetadata {
    pub path: String,
    pub duration_ms: i64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub audio_channels: Option<u16>,
    pub has_video: bool,
    pub has_audio: bool,
}

/// Probes duration, resolution, FPS, and codecs via `ffprobe` (JSON output).
pub fn probe_media(path: &Path) -> Result<MediaMetadata, MediaError> {
    if !ffprobe_available() {
        return Err(MediaError::FfprobeNotFound);
    }
    let output = hidden_command("ffprobe")
        .arg("-v")
        .arg("error")
        .arg("-print_format")
        .arg("json")
        .arg("-show_format")
        .arg("-show_streams")
        .arg(path)
        .output()?;

    if !output.status.success() {
        return Err(MediaError::ProcessFailed {
            program: "ffprobe".to_string(),
            code: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }

    let json: Value = serde_json::from_slice(&output.stdout)?;
    let duration_sec = json
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);

    let mut meta = MediaMetadata {
        path: path.to_string_lossy().to_string(),
        duration_ms: (duration_sec * 1000.0).round() as i64,
        width: 0,
        height: 0,
        fps: 0.0,
        video_codec: None,
        audio_codec: None,
        sample_rate: None,
        audio_channels: None,
        has_video: false,
        has_audio: false,
    };

    if let Some(streams) = json.get("streams").and_then(|s| s.as_array()) {
        for stream in streams {
            let codec_type = stream
                .get("codec_type")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            match codec_type {
                "video" if !meta.has_video => {
                    meta.has_video = true;
                    meta.width = stream.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    meta.height = stream.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    meta.video_codec = stream
                        .get("codec_name")
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    if let Some(rate) = stream.get("r_frame_rate").and_then(|v| v.as_str()) {
                        meta.fps = parse_rational(rate);
                    }
                }
                "audio" if !meta.has_audio => {
                    meta.has_audio = true;
                    meta.audio_codec = stream
                        .get("codec_name")
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    meta.sample_rate = stream
                        .get("sample_rate")
                        .and_then(|v| v.as_str())
                        .and_then(|s| s.parse::<u32>().ok());
                    meta.audio_channels = stream
                        .get("channels")
                        .and_then(|v| v.as_u64())
                        .map(|c| c as u16);
                }
                _ => {}
            }
        }
    }

    Ok(meta)
}

/// Decodes a single video frame at `time_ms` to raw RGBA8 bytes (`width * height * 4`).
pub fn decode_video_frame_rgba(
    path: &Path,
    time_ms: f64,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, MediaError> {
    if !ffmpeg_available() {
        return Err(MediaError::FfmpegNotFound);
    }
    let w = width.max(2);
    let h = height.max(2);
    let sec = (time_ms.max(0.0) / 1000.0).to_string();
    let scale = format!("scale={w}:{h}");

    let output = hidden_command("ffmpeg")
        .arg("-v")
        .arg("error")
        .arg("-ss")
        .arg(sec)
        .arg("-i")
        .arg(path)
        .arg("-frames:v")
        .arg("1")
        .arg("-vf")
        .arg(scale)
        .arg("-f")
        .arg("rawvideo")
        .arg("-pix_fmt")
        .arg("rgba")
        .arg("pipe:1")
        .output()?;

    if !output.status.success() {
        return Err(MediaError::ProcessFailed {
            program: "ffmpeg".to_string(),
            code: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }
    let expected = (w * h * 4) as usize;
    if output.stdout.len() < expected {
        return Err(MediaError::InvalidOutput(format!(
            "expected {expected} RGBA bytes, got {}",
            output.stdout.len()
        )));
    }
    let mut frame = output.stdout;
    frame.truncate(expected);
    Ok(frame)
}

/// Lightweight bounded cache for decoded video preview frames.
pub struct VideoFrameCache {
    max_entries: usize,
    entries: HashMap<(String, i64, u32, u32), Vec<u8>>,
    order: Vec<(String, i64, u32, u32)>,
}

impl VideoFrameCache {
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries: max_entries.max(4),
            entries: HashMap::new(),
            order: Vec::new(),
        }
    }

    pub fn get_or_decode(
        &mut self,
        path: &Path,
        time_ms: f64,
        width: u32,
        height: u32,
    ) -> Result<&[u8], MediaError> {
        // Quantize timestamp to 16ms (~60fps buckets) for scrub reuse with true LRU eviction.
        let bucket = (time_ms / 16.0).round() as i64;
        let key = (path.to_string_lossy().to_string(), bucket, width, height);
        if self.entries.contains_key(&key) {
            if let Some(pos) = self.order.iter().position(|k| k == &key) {
                let touched = self.order.remove(pos);
                self.order.push(touched);
            }
        } else {
            let bytes = decode_video_frame_rgba(path, (bucket * 16) as f64, width, height)?;
            if self.entries.len() >= self.max_entries {
                if let Some(oldest) = self.order.first().cloned() {
                    self.order.remove(0);
                    self.entries.remove(&oldest);
                }
            }
            self.order.push(key.clone());
            self.entries.insert(key.clone(), bytes);
        }
        self.entries
            .get(&key)
            .map(Vec::as_slice)
            .ok_or_else(|| MediaError::InvalidOutput("cache lookup failed".to_string()))
    }
}

/// Interleaved `f32` PCM audio buffer in `[-1.0, 1.0]`.
#[derive(Debug, Clone)]
pub struct AudioBuffer {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub channels: u16,
}

impl AudioBuffer {
    pub fn frame_count(&self) -> usize {
        if self.channels == 0 {
            return 0;
        }
        self.samples.len() / usize::from(self.channels)
    }

    pub fn duration_ms(&self) -> f64 {
        if self.sample_rate == 0 {
            return 0.0;
        }
        (self.frame_count() as f64 / f64::from(self.sample_rate)) * 1000.0
    }
}

/// Extracts audio track from any media file into interleaved `f32le` PCM via FFmpeg.
pub fn extract_audio_pcm_f32(
    path: &Path,
    target_sample_rate: u32,
    channels: u16,
) -> Result<AudioBuffer, MediaError> {
    if !ffmpeg_available() {
        return Err(MediaError::FfmpegNotFound);
    }
    let sr = target_sample_rate.max(8000);
    let ch = channels.clamp(1, 2);

    let output = hidden_command("ffmpeg")
        .arg("-v")
        .arg("error")
        .arg("-i")
        .arg(path)
        .arg("-vn")
        .arg("-ac")
        .arg(ch.to_string())
        .arg("-ar")
        .arg(sr.to_string())
        .arg("-f")
        .arg("f32le")
        .arg("pipe:1")
        .output()?;

    if !output.status.success() {
        return Err(MediaError::ProcessFailed {
            program: "ffmpeg".to_string(),
            code: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }

    let mut samples = Vec::with_capacity(output.stdout.len() / 4);
    for chunk in output.stdout.chunks_exact(4) {
        samples.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }

    Ok(AudioBuffer {
        samples,
        sample_rate: sr,
        channels: ch,
    })
}

/// Computes normalized `(min, max)` waveform peak buckets in `[-1.0, 1.0]` for timeline rendering.
pub fn compute_waveform_peaks(
    samples: &[f32],
    channels: u16,
    buckets: usize,
) -> Vec<(f32, f32)> {
    if samples.is_empty() || channels == 0 || buckets == 0 {
        return Vec::new();
    }
    let ch = usize::from(channels);
    let total_frames = samples.len() / ch;
    if total_frames == 0 {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(buckets);
    for b in 0..buckets {
        let f0 = (b * total_frames) / buckets;
        let f1 = (((b + 1) * total_frames) / buckets).max(f0 + 1).min(total_frames);
        let mut min_v = 0.0_f32;
        let mut max_v = 0.0_f32;
        for f in f0..f1 {
            let base = f * ch;
            let mut mono = 0.0_f32;
            for c in 0..ch {
                mono += samples.get(base + c).copied().unwrap_or(0.0);
            }
            mono /= ch as f32;
            min_v = min_v.min(mono);
            max_v = max_v.max(mono);
        }
        out.push((min_v.clamp(-1.0, 1.0), max_v.clamp(-1.0, 1.0)));
    }
    out
}

fn parse_rational(s: &str) -> f64 {
    if let Some((num, den)) = s.split_once('/') {
        let n = num.parse::<f64>().unwrap_or(0.0);
        let d = den.parse::<f64>().unwrap_or(1.0);
        if d.abs() > 1e-6 {
            return n / d;
        }
    }
    s.parse::<f64>().unwrap_or(0.0)
}
