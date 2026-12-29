use dm_core::{Color, Scene, SceneElement, SceneElementType};
use dm_media::*;
use tempfile::TempDir;

#[test]
fn waveform_peaks_compute_expected_bounds() {
    let mut pcm = Vec::new();
    for i in 0..400 {
        let v = (i as f32 / 40.0 * std::f32::consts::TAU).sin();
        pcm.push(v); // L
        pcm.push(v); // R
    }
    let peaks = compute_waveform_peaks(&pcm, 2, 16);
    assert_eq!(peaks.len(), 16);
    for (mn, mx) in &peaks {
        assert!(*mn >= -1.0 && *mx <= 1.0);
        assert!(*mn <= *mx);
    }
    assert!(compute_waveform_peaks(&[], 2, 10).is_empty());
}

#[test]
fn ffmpeg_probe_decode_waveform_and_scene_exports() {
    if !ffmpeg_available() || !ffprobe_available() {
        eprintln!("Skipping FFmpeg integration test: ffmpeg/ffprobe not found.");
        return;
    }

    let dir = TempDir::new().expect("tempdir");
    // Path with space to verify safe separate `.arg(...)` invocation!
    let clip_path = dir.path().join("test clip.mp4");

    // 1. Generate a tiny 0.5s video+audio test clip via FFmpeg lavfi.
    let status = hidden_command("ffmpeg")
        .arg("-y")
        .arg("-v")
        .arg("error")
        .arg("-f")
        .arg("lavfi")
        .arg("-i")
        .arg("color=c=blue:s=160x120:d=0.5:r=10")
        .arg("-f")
        .arg("lavfi")
        .arg("-i")
        .arg("sine=frequency=440:duration=0.5")
        .arg("-c:v")
        .arg("libx264")
        .arg("-pix_fmt")
        .arg("yuv420p")
        .arg("-c:a")
        .arg("aac")
        .arg(&clip_path)
        .status()
        .expect("spawn ffmpeg testsrc");
    assert!(status.success(), "failed to create test clip");

    // 2. probe_media
    let meta = probe_media(&clip_path).expect("probe_media");
    assert!(meta.has_video && meta.has_audio);
    assert_eq!(meta.width, 160);
    assert_eq!(meta.height, 120);
    assert!(meta.duration_ms >= 400);

    // 3. decode_video_frame_rgba
    let rgba = decode_video_frame_rgba(&clip_path, 100.0, 80, 60).expect("decode frame");
    assert_eq!(rgba.len(), 80 * 60 * 4);

    // 4. extract_audio_pcm_f32 + waveform peaks
    let buf = extract_audio_pcm_f32(&clip_path, 16_000, 1).expect("extract pcm");
    assert!(buf.frame_count() >= 6000);
    let peaks = compute_waveform_peaks(&buf.samples, buf.channels, 32);
    assert_eq!(peaks.len(), 32);

    // 5. Export short MP4 (H.264) and GIF from a dm_core Scene via headless OffscreenRenderer!
    let mut scene = Scene::new("Export Smoke", 160, 120, 1000, 500);
    scene.background = Color::rgba(0.1, 0.1, 0.15, 1.0);
    scene
        .elements
        .push(SceneElement::new(1, "Box", SceneElementType::Shape));

    let mp4_out = dir.path().join("out smoke.mp4");
    let h_mp4 = start_export(
        scene.clone(),
        ExportSettings {
            format: ExportContainer::Mp4H264,
            output_path: mp4_out.clone(),
            width: 160,
            height: 120,
            fps: 10.0,
            crf: 28,
            bitrate_kbps: 128,
            audio_path: None,
            duration_ms: 400,
            effects: vec![],
            fonts: vec![],
        },
    );
    let mut last_mp4 = None;
    for p in h_mp4.rx.iter() {
        last_mp4 = Some(p);
    }
    let last_mp4 = last_mp4.expect("mp4 progress");
    assert!(last_mp4.error.is_none(), "MP4 export error: {:?}", last_mp4.error);
    assert!(last_mp4.done && !last_mp4.cancelled);
    assert!(std::fs::metadata(&mp4_out).expect("mp4 meta").len() > 0);

    let gif_out = dir.path().join("out.gif");
    let h_gif = start_export(
        scene.clone(),
        ExportSettings {
            format: ExportContainer::Gif,
            output_path: gif_out.clone(),
            width: 120,
            height: 90,
            fps: 10.0,
            crf: 28,
            bitrate_kbps: 128,
            audio_path: None,
            duration_ms: 300,
            effects: vec![],
            fonts: vec![],
        },
    );
    let mut last_gif = None;
    for p in h_gif.rx.iter() {
        last_gif = Some(p);
    }
    let last_gif = last_gif.expect("gif progress");
    assert!(last_gif.error.is_none(), "GIF export error: {:?}", last_gif.error);
    assert!(std::fs::metadata(&gif_out).expect("gif meta").len() > 0);

    let png_base = dir.path().join("seq.png");
    let h_png = start_export(
        scene,
        ExportSettings {
            format: ExportContainer::PngSequence,
            output_path: png_base,
            width: 120,
            height: 90,
            fps: 10.0,
            crf: 28,
            bitrate_kbps: 128,
            audio_path: None,
            duration_ms: 200,
            effects: vec![],
            fonts: vec![],
        },
    );
    let mut last_png = None;
    for p in h_png.rx.iter() {
        last_png = Some(p);
    }
    let last_png = last_png.expect("png seq progress");
    assert!(last_png.error.is_none(), "PNG seq error: {:?}", last_png.error);
    assert!(dir.path().join("seq_00001.png").exists());
}
