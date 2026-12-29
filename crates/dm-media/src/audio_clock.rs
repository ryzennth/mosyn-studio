use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use dm_storage::AudioResampler;

use crate::error::MediaError;
use crate::ffmpeg::AudioBuffer;

/// Lock-free real-time audio player & master playback clock built on `cpal`.
///
/// The audio callback reads ONLY from an immutable `Arc<AudioBuffer>` plus
/// `AtomicU64` cursor and `AtomicBool` flags — **never locking any `Mutex`** —
/// so playback is free of deadlocks and audio glitches.
pub struct AudioClock {
    stream: Option<cpal::Stream>,
    cursor_samples: Arc<AtomicU64>,
    playing: Arc<AtomicBool>,
    looping: Arc<AtomicBool>,
    sample_rate: u32,
    total_frames: u64,
}

impl AudioClock {
    /// Creates an idle clock without opening an audio device yet.
    pub fn silent(sample_rate: u32) -> Self {
        Self {
            stream: None,
            cursor_samples: Arc::new(AtomicU64::new(0)),
            playing: Arc::new(AtomicBool::new(false)),
            looping: Arc::new(AtomicBool::new(true)),
            sample_rate: sample_rate.max(8000),
            total_frames: 0,
        }
    }

    /// Loads a decoded [`AudioBuffer`] and starts a non-blocking `cpal` output stream.
    pub fn open_with_buffer(
        buffer: Arc<AudioBuffer>,
        resampler: AudioResampler,
    ) -> Result<Self, MediaError> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| MediaError::Audio("no default audio output device".to_string()))?;
        let supported = device
            .default_output_config()
            .map_err(|e| MediaError::Audio(e.to_string()))?;
        let out_rate = supported.sample_rate();
        let out_ch = supported.channels() as usize;

        let cursor_samples = Arc::new(AtomicU64::new(0));
        let playing = Arc::new(AtomicBool::new(false));
        let looping = Arc::new(AtomicBool::new(true));

        let c_cursor = cursor_samples.clone();
        let c_playing = playing.clone();
        let c_looping = looping.clone();
        let src_rate = f64::from(buffer.sample_rate.max(1));
        let src_frames = buffer.frame_count() as f64;
        let ratio = src_rate / f64::from(out_rate.max(1));

        let err_fn = |err| {
            eprintln!("dm-media audio stream error: {err}");
        };

        let stream_config: cpal::StreamConfig = supported.clone().into();
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => device
                .build_output_stream(
                    stream_config,
                    move |data: &mut [f32], _| {
                        fill_f32(
                            data,
                            out_ch,
                            &buffer,
                            ratio,
                            src_frames,
                            resampler,
                            &c_cursor,
                            &c_playing,
                            &c_looping,
                        );
                    },
                    err_fn,
                    None,
                )
                .map_err(|e| MediaError::Audio(e.to_string()))?,
            cpal::SampleFormat::I16 => device
                .build_output_stream(
                    stream_config,
                    move |data: &mut [i16], _| {
                        let mut tmp = vec![0.0_f32; data.len()];
                        fill_f32(
                            &mut tmp,
                            out_ch,
                            &buffer,
                            ratio,
                            src_frames,
                            resampler,
                            &c_cursor,
                            &c_playing,
                            &c_looping,
                        );
                        for (dst, s) in data.iter_mut().zip(tmp.iter()) {
                            *dst = (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
                        }
                    },
                    err_fn,
                    None,
                )
                .map_err(|e| MediaError::Audio(e.to_string()))?,
            other => {
                return Err(MediaError::Audio(format!(
                    "unsupported sample format: {other:?}"
                )));
            }
        };

        stream.play().map_err(|e| MediaError::Audio(e.to_string()))?;

        Ok(Self {
            stream: Some(stream),
            cursor_samples,
            playing,
            looping,
            sample_rate: out_rate,
            total_frames: ((src_frames / ratio).ceil() as u64).max(1),
        })
    }

    pub fn set_playing(&self, play: bool) {
        self.playing.store(play, Ordering::Release);
    }

    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Acquire)
    }

    pub fn set_looping(&self, loop_playback: bool) {
        self.looping.store(loop_playback, Ordering::Release);
    }

    pub fn seek_ms(&self, time_ms: f64) {
        let frame = ((time_ms.max(0.0) / 1000.0) * f64::from(self.sample_rate)) as u64;
        let clamped = if self.total_frames > 0 {
            frame.min(self.total_frames)
        } else {
            frame
        };
        self.cursor_samples.store(clamped, Ordering::Release);
    }

    /// Returns the authoritative hardware audio-clock position in milliseconds.
    pub fn current_time_ms(&self) -> f64 {
        let frames = self.cursor_samples.load(Ordering::Acquire) as f64;
        (frames / f64::from(self.sample_rate.max(1))) * 1000.0
    }

    pub fn has_device(&self) -> bool {
        self.stream.is_some()
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_f32(
    data: &mut [f32],
    out_ch: usize,
    buffer: &AudioBuffer,
    ratio: f64,
    src_frames: f64,
    resampler: AudioResampler,
    cursor: &AtomicU64,
    playing: &AtomicBool,
    looping: &AtomicBool,
) {
    if !playing.load(Ordering::Acquire) || out_ch == 0 || buffer.channels == 0 || src_frames <= 0.0 {
        data.fill(0.0);
        return;
    }

    let mut pos = cursor.load(Ordering::Relaxed);
    let src_ch = usize::from(buffer.channels);
    let max_frame = buffer.frame_count();

    for frame_slice in data.chunks_exact_mut(out_ch) {
        let src_pos = (pos as f64) * ratio;
        if src_pos >= src_frames {
            if looping.load(Ordering::Acquire) {
                pos = 0;
            } else {
                frame_slice.fill(0.0);
                playing.store(false, Ordering::Release);
                continue;
            }
        }
        let s_pos = (pos as f64) * ratio;
        for (c, out_sample) in frame_slice.iter_mut().enumerate() {
            let sc = c.min(src_ch - 1);
            *out_sample = sample_resampled(&buffer.samples, src_ch, max_frame, sc, s_pos, resampler);
        }
        pos += 1;
    }

    cursor.store(pos, Ordering::Release);
}

fn sample_resampled(
    samples: &[f32],
    channels: usize,
    frames: usize,
    ch: usize,
    pos: f64,
    mode: AudioResampler,
) -> f32 {
    if frames == 0 {
        return 0.0;
    }
    let idx = |f: isize| -> f32 {
        let clamped = f.clamp(0, (frames - 1) as isize) as usize;
        samples.get(clamped * channels + ch).copied().unwrap_or(0.0)
    };

    match mode {
        AudioResampler::Neighbor => idx(pos.round() as isize),
        AudioResampler::Linear => {
            let i0 = pos.floor() as isize;
            let frac = (pos - i0 as f64) as f32;
            idx(i0) * (1.0 - frac) + idx(i0 + 1) * frac
        }
        AudioResampler::SincLow | AudioResampler::SincMid | AudioResampler::SincHigh => {
            let half_taps = match mode {
                AudioResampler::SincLow => 2_isize,
                AudioResampler::SincMid => 4_isize,
                _ => 6_isize,
            };
            let base = pos.floor() as isize;
            let mut sum = 0.0_f32;
            let mut wsum = 0.0_f32;
            for k in (1 - half_taps)..=half_taps {
                let d = (pos - (base + k) as f64) as f32;
                let w = windowed_sinc(d, half_taps as f32);
                sum += idx(base + k) * w;
                wsum += w;
            }
            if wsum.abs() > 1e-6 {
                sum / wsum
            } else {
                idx(base)
            }
        }
    }
}

fn windowed_sinc(x: f32, half_width: f32) -> f32 {
    if x.abs() < 1e-5 {
        return 1.0;
    }
    if x.abs() >= half_width {
        return 0.0;
    }
    let px = x * std::f32::consts::PI;
    let sinc = px.sin() / px;
    let hann = 0.5 * (1.0 + (px / half_width).cos());
    sinc * hann
}
