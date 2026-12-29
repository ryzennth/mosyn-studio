use std::io::Write;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use dm_core::Scene;
use dm_render::OffscreenRenderer;

use crate::error::MediaError;
use crate::ffmpeg::{ffmpeg_available, hidden_command};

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

fn run_export(
    scene: &Scene,
    settings: &ExportSettings,
    cancel: &AtomicBool,
    tx: &mpsc::Sender<ExportProgress>,
) -> Result<u32, MediaError> {
    if !ffmpeg_available() {
        return Err(MediaError::FfmpegNotFound);
    }

    // Audio-only M4A export.
    if settings.format == ExportContainer::M4aAudio {
        let Some(audio_src) = &settings.audio_path else {
            return Err(MediaError::InvalidOutput(
                "no audio track selected for M4A export".to_string(),
            ));
        };
        let mut child = hidden_command("ffmpeg")
            .arg("-y")
            .arg("-v")
            .arg("error")
            .arg("-i")
            .arg(audio_src)
            .arg("-t")
            .arg(format!("{:.3}", f64::from(settings.duration_ms.max(100)) / 1000.0))
            .arg("-c:a")
            .arg("aac")
            .arg("-b:a")
            .arg(format!("{}k", settings.bitrate_kbps.max(64)))
            .arg(&settings.output_path)
            .spawn()?;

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
    let dur_sec = f64::from(settings.duration_ms.max(100)) / 1000.0;
    let total_frames = ((dur_sec * fps).round() as u32).max(1);

    let mut renderer = OffscreenRenderer::new_headless()?;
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

    if let Some(audio) = &settings.audio_path {
        if matches!(settings.format, ExportContainer::Mp4H264 | ExportContainer::WebmVp9) {
            cmd.arg("-i").arg(audio).arg("-shortest");
        }
    }

    match settings.format {
        ExportContainer::Mp4H264 => {
            cmd.arg("-c:v")
                .arg("libx264")
                .arg("-pix_fmt")
                .arg("yuv420p")
                .arg("-crf")
                .arg(settings.crf.clamp(12, 40).to_string());
            if settings.audio_path.is_some() {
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
            if settings.audio_path.is_some() {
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
                .unwrap_or_else(|| std::path::Path::new("."));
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
