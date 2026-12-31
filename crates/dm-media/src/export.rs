use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use dm_core::{Scene, SceneElementType};
use dm_render::OffscreenRenderer;
use dm_storage::resolve_media_path;

use crate::error::MediaError;
use crate::ffmpeg::{hidden_command, preflight_ffmpeg};
use crate::media_loader::SceneMediaLoader;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportContainer {
    Mp4H264,
    WebmVp9,
    Gif,
    PngSequence,
    M4aAudio,
}

impl ExportContainer {
    pub const ALL: [Self; 5] = [
        Self::Mp4H264,
        Self::WebmVp9,
        Self::Gif,
        Self::PngSequence,
        Self::M4aAudio,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Mp4H264 => "MP4 (H.264)",
            Self::WebmVp9 => "WebM (VP9)",
            Self::Gif => "GIF",
            Self::PngSequence => "PNG Sequence",
            Self::M4aAudio => "M4A (AAC Audio)",
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Mp4H264 => "mp4",
            Self::WebmVp9 => "webm",
            Self::Gif => "gif",
            Self::PngSequence => "png",
            Self::M4aAudio => "m4a",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExportEffectAsset {
    pub schema: dm_core::EffectSchema,
    pub wgsl_source: String,
}

/// Positioned audio clip included in video/audio export muxing.
#[derive(Debug, Clone)]
pub struct ExportAudioClip {
    pub path: PathBuf,
    pub start_ms: i32,
    pub in_ms: i32,
    pub duration_ms: i32,
    pub gain: f32,
    pub fade_in_ms: i32,
    pub fade_out_ms: i32,
}

/// Recursively collects all active audio layers (including nested groups) with timeline offsets.
pub fn collect_scene_audio_clips(scene: &Scene, project_dir: Option<&Path>) -> Vec<ExportAudioClip> {
    let mut out = Vec::new();
    collect_audio_recursive(scene, 0, project_dir, &mut out);
    out
}

fn collect_audio_recursive(
    scene: &Scene,
    parent_offset_ms: i32,
    project_dir: Option<&Path>,
    out: &mut Vec<ExportAudioClip>,
) {
    for el in &scene.elements {
        if el.hidden {
            continue;
        }
        let abs_start = parent_offset_ms.saturating_add(el.start_time_ms);
        if let Some(nested) = el.nested_scene.as_deref() {
            collect_audio_recursive(nested, abs_start, project_dir, out);
        }
        if el.element_type == SceneElementType::Audio {
            if let Some(src) = el.audio_src.as_deref() {
                if !src.trim().is_empty() {
                    let resolved = resolve_media_path(src, project_dir);
                    if resolved.is_file() {
                        let gain = el.gain.evaluate(0.0).max(0.0);
                        let dur = (el.end_time_ms - el.start_time_ms).max(1);
                        if gain > 0.0001 {
                            out.push(ExportAudioClip {
                                path: resolved,
                                start_ms: abs_start.max(0),
                                in_ms: el.in_time_ms.max(0),
                                duration_ms: dur,
                                gain,
                                fade_in_ms: el.fade_in_ms.max(0),
                                fade_out_ms: el.fade_out_ms.max(0),
                            });
                        }
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExportSettings {
    pub format: ExportContainer,
    pub output_path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub crf: u32,
    pub bitrate_kbps: u32,
    pub audio_path: Option<PathBuf>,
    pub audio_clips: Vec<ExportAudioClip>,
    pub project_dir: Option<PathBuf>,
    pub duration_ms: i32,
    /// Full effect registry synced identically with live preview (`dm-app`).
    pub effects: Vec<ExportEffectAsset>,
    /// Raw `.ttf`/`.otf` font bytes keyed identically to live preview (`"family::style"` / `"__default__"`).
    pub fonts: Vec<(String, Vec<u8>)>,
}

#[derive(Debug, Clone)]
pub struct ExportProgress {
    pub frame: u32,
    pub total_frames: u32,
    pub done: bool,
    pub cancelled: bool,
    pub error: Option<String>,
}

/// Handle to a running background export worker with hard process cancellation (`child.kill()`).
pub struct ExportHandle {
    pub rx: Receiver<ExportProgress>,
    cancel_flag: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl ExportHandle {
    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::Release);
    }

    pub fn join(mut self) {
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

/// Spawns a non-blocking export job rendering frames via headless `OffscreenRenderer`
/// and piping raw RGBA straight to `ffmpeg` (with cancel via `child.kill()`).
pub fn start_export(scene: Scene, settings: ExportSettings) -> ExportHandle {
    let (tx, rx) = mpsc::channel();
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let cancel_thread = cancel_flag.clone();

    let join = thread::spawn(move || {
        let res = run_export(&scene, &settings, &cancel_thread, &tx);
        match res {
            Ok(total) => {
                let _ = tx.send(ExportProgress {
                    frame: total,
                    total_frames: total,
                    done: true,
                    cancelled: false,
                    error: None,
                });
            }
            Err(MediaError::Cancelled) => {
                let _ = tx.send(ExportProgress {
                    frame: 0,
                    total_frames: 0,
                    done: true,
                    cancelled: true,
                    error: None,
                });
            }
            Err(e) => {
                let _ = tx.send(ExportProgress {
                    frame: 0,
                    total_frames: 0,
                    done: true,
                    cancelled: false,
                    error: Some(e.to_string()),
                });
            }
        }
    });

    ExportHandle {
        rx,
        cancel_flag,
        join: Some(join),
    }
}

/// Builds the FFmpeg audio `-filter_complex` graph assuming input `0` is video (`pipe:0`)
/// and audio clips start at input index `1`.
pub fn build_audio_filter_complex(clips: &[ExportAudioClip], comp_duration_ms: i32) -> String {
    build_audio_filter_complex_with_offset(clips, comp_duration_ms, 1)
}

/// Builds the FFmpeg audio `-filter_complex` graph with a configurable starting input index
/// (`1` when muxed with video, `0` for audio-only `M4aAudio` exports) supporting any number of clips.
pub fn build_audio_filter_complex_with_offset(
    clips: &[ExportAudioClip],
    comp_duration_ms: i32,
    input_offset: usize,
) -> String {
    let total_sec = (f64::from(comp_duration_ms.max(1)) / 1000.0).max(0.001);
    let mut parts = Vec::new();
    let mut labels = Vec::new();

    for (idx, clip) in clips.iter().enumerate() {
        let input_idx = idx + input_offset;
        let in_sec = f64::from(clip.in_ms.max(0)) / 1000.0;
        let dur_sec = f64::from(clip.duration_ms.max(1)) / 1000.0;
        let out_lbl = format!("[a{idx}]");
        let mut chain = format!(
            "[{input_idx}:a]atrim=start={in_sec:.3}:duration={dur_sec:.3},asetpts=PTS-STARTPTS"
        );
        if (clip.gain - 1.0).abs() > 0.001 {
            chain.push_str(&format!(",volume={:.4}", clip.gain.clamp(0.0, 4.0)));
        }
        if clip.fade_in_ms > 0 {
            let fi_sec = (f64::from(clip.fade_in_ms.min(clip.duration_ms.max(1))) / 1000.0).max(0.001);
            chain.push_str(&format!(",afade=t=in:st=0:d={fi_sec:.3}"));
        }
        if clip.fade_out_ms > 0 {
            let fo_sec = (f64::from(clip.fade_out_ms.min(clip.duration_ms.max(1))) / 1000.0).max(0.001);
            let st_sec = (dur_sec - fo_sec).max(0.0);
            chain.push_str(&format!(",afade=t=out:st={st_sec:.3}:d={fo_sec:.3}"));
        }
        if clip.start_ms > 0 {
            let d = clip.start_ms;
            chain.push_str(&format!(",adelay={d}|{d}:all=1"));
        }
        chain.push_str(&format!(",apad=whole_dur={total_sec:.3}{out_lbl}"));
        parts.push(chain);
        labels.push(out_lbl);
    }

    if labels.len() == 1 {
        let single = parts[0].replace(&labels[0], "[aout]");
        single
    } else {
        parts.push(format!(
            "{}amix=inputs={}:normalize=0:dropout_transition=0,apad=whole_dur={total_sec:.3}[aout]",
            labels.join(""),
            labels.len()
        ));
        parts.join(";")
    }
}

fn resolve_audio_clips(settings: &ExportSettings) -> Vec<ExportAudioClip> {
    if !settings.audio_clips.is_empty() {
        return settings.audio_clips.clone();
    }
    if let Some(p) = &settings.audio_path {
        if p.is_file() {
            return vec![ExportAudioClip {
                path: p.clone(),
                start_ms: 0,
                in_ms: 0,
                duration_ms: settings.duration_ms.max(1),
                gain: 1.0,
                fade_in_ms: 0,
                fade_out_ms: 0,
            }];
        }
    }
    Vec::new()
}

fn run_export(
    scene: &Scene,
    settings: &ExportSettings,
    cancel: &AtomicBool,
    tx: &mpsc::Sender<ExportProgress>,
) -> Result<u32, MediaError> {
    // Preflight checks: FFmpeg location, rawvideo demuxer support, and target encoder.
    let _report = preflight_ffmpeg(settings.format)?;

    if settings.duration_ms < 1 {
        return Err(MediaError::InvalidOutput(
            "Composition duration must be at least 1 ms.".to_string(),
        ));
    }

    let dur_sec = f64::from(settings.duration_ms) / 1000.0;
    let audio_clips = resolve_audio_clips(settings);

    // Audio-only M4A export.
    if settings.format == ExportContainer::M4aAudio {
        if audio_clips.is_empty() {
            return Err(MediaError::InvalidOutput(
                "No audio track selected for M4A export.".to_string(),
            ));
        }
        let mut cmd = hidden_command("ffmpeg");
        cmd.arg("-y").arg("-v").arg("error");
        let filter = build_audio_filter_complex_with_offset(&audio_clips, settings.duration_ms, 0);
        for clip in &audio_clips {
            cmd.arg("-i").arg(&clip.path);
        }
        cmd.arg("-filter_complex")
            .arg(filter)
            .arg("-map")
            .arg("[aout]")
            .arg("-t")
            .arg(format!("{dur_sec:.3}"))
            .arg("-c:a")
            .arg("aac")
            .arg("-b:a")
            .arg(format!("{}k", settings.bitrate_kbps.max(64)))
            .arg(&settings.output_path);

        let mut child = cmd.stderr(Stdio::piped()).spawn()?;

        loop {
            if cancel.load(Ordering::Acquire) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(MediaError::Cancelled);
            }
            if let Some(status) = child.try_wait()? {
                if !status.success() {
                    return Err(MediaError::ProcessFailed {
                        program: "ffmpeg".to_string(),
                        code: status.code(),
                        stderr: "M4A encode failed".to_string(),
                    });
                }
                return Ok(1);
            }
            thread::sleep(std::time::Duration::from_millis(25));
        }
    }

    let w = (settings.width.max(16) / 2) * 2;
    let h = (settings.height.max(16) / 2) * 2;
    let fps = settings.fps.clamp(1.0, 120.0);
    // Respect exact composition duration (e.g. 150ms @ 60fps -> 9 frames, never silently bumped to 60).
    let total_frames = ((dur_sec * fps).round() as u32).max(1);

    let mut renderer = OffscreenRenderer::new_headless()?;
    let mut media_loader = SceneMediaLoader::default();
    // Parity with live preview: register the exact same effects and font atlases on the export renderer.
    for fx in &settings.effects {
        renderer.register_effect_lazy(fx.schema.clone(), fx.wgsl_source.clone());
    }
    for (key, bytes) in &settings.fonts {
        renderer.register_font_bytes(key.clone(), bytes.clone());
    }

    let mut cmd = hidden_command("ffmpeg");
    cmd.arg("-y")
        .arg("-v")
        .arg("error")
        .arg("-f")
        .arg("rawvideo")
        .arg("-pix_fmt")
        .arg("rgba")
        .arg("-s")
        .arg(format!("{w}x{h}"))
        .arg("-r")
        .arg(format!("{fps:.3}"))
        .arg("-i")
        .arg("pipe:0");

    let has_mux_audio = !audio_clips.is_empty()
        && matches!(settings.format, ExportContainer::Mp4H264 | ExportContainer::WebmVp9);
    if has_mux_audio {
        for clip in &audio_clips {
            cmd.arg("-i").arg(&clip.path);
        }
        let filter = build_audio_filter_complex(&audio_clips, settings.duration_ms);
        cmd.arg("-filter_complex")
            .arg(filter)
            .arg("-map")
            .arg("0:v:0")
            .arg("-map")
            .arg("[aout]");
        // Strictly preserve full composition duration instead of truncating with `-shortest`.
        cmd.arg("-t").arg(format!("{dur_sec:.3}"));
    }

    match settings.format {
        ExportContainer::Mp4H264 => {
            cmd.arg("-c:v")
                .arg("libx264")
                .arg("-pix_fmt")
                .arg("yuv420p")
                .arg("-crf")
                .arg(settings.crf.clamp(12, 40).to_string());
            if has_mux_audio {
                cmd.arg("-c:a")
                    .arg("aac")
                    .arg("-b:a")
                    .arg(format!("{}k", settings.bitrate_kbps.max(96)));
            }
            cmd.arg(&settings.output_path);
        }
        ExportContainer::WebmVp9 => {
            cmd.arg("-c:v")
                .arg("libvpx-vp9")
                .arg("-pix_fmt")
                .arg("yuv420p")
                .arg("-crf")
                .arg(settings.crf.clamp(15, 50).to_string())
                .arg("-b:v")
                .arg("0");
            if has_mux_audio {
                cmd.arg("-c:a").arg("libopus");
            }
            cmd.arg(&settings.output_path);
        }
        ExportContainer::Gif => {
            cmd.arg("-vf")
                .arg("split[s0][s1];[s0]palettegen[p];[s1][p]paletteuse")
                .arg(&settings.output_path);
        }
        ExportContainer::PngSequence => {
            let parent = settings
                .output_path
                .parent()
                .unwrap_or_else(|| Path::new("."));
            let stem = settings
                .output_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("frame");
            let pattern = parent.join(format!("{stem}_%05d.png"));
            cmd.arg(pattern);
        }
        ExportContainer::M4aAudio => {}
    }

    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| MediaError::InvalidOutput("failed to open ffmpeg stdin".to_string()))?;

    for f in 0..total_frames {
        if cancel.load(Ordering::Acquire) {
            drop(stdin);
            let _ = child.kill();
            let _ = child.wait();
            return Err(MediaError::Cancelled);
        }

        let t_ms = (f64::from(f) / fps) * 1000.0;
        media_loader.sync_scene_media_textures(
            &mut renderer,
            scene,
            t_ms,
            settings.project_dir.as_deref(),
        );
        renderer.render_scene(scene, t_ms, w, h)?;
        let rgba = renderer.readback_present_rgba8()?;
        stdin.write_all(&rgba)?;

        let _ = tx.send(ExportProgress {
            frame: f + 1,
            total_frames,
            done: false,
            cancelled: false,
            error: None,
        });
    }

    drop(stdin);
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(MediaError::ProcessFailed {
            program: "ffmpeg".to_string(),
            code: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }

    Ok(total_frames)
}
