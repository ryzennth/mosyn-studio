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
            audio_clips: vec![],
            project_dir: None,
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
            audio_clips: vec![],
            project_dir: None,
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
            audio_clips: vec![],
            project_dir: None,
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

#[test]
fn pexels_parse_photos_and_videos_preferring_hd_over_4k() {
    let photos_json = r#"{
      "page": 2,
      "per_page": 12,
      "total_results": 250,
      "next_page": "https://api.pexels.com/v1/search/?page=3&query=sunset",
      "photos": [
        {
          "id": 12345,
          "width": 4000,
          "height": 2667,
          "url": "https://www.pexels.com/photo/sunset-12345/",
          "photographer": "Jane Doe",
          "alt": "Golden sunset over ocean",
          "src": {
            "original": "https://images.pexels.com/photos/12345/pexels-photo-12345.jpeg",
            "large2x": "https://images.pexels.com/photos/12345/pexels-photo-12345.jpeg?auto=compress&w=1880",
            "medium": "https://images.pexels.com/photos/12345/pexels-photo-12345.jpeg?auto=compress&w=350"
          }
        }
      ]
    }"#;

    let photo_res = parse_photos_response(photos_json).expect("parse photos");
    assert_eq!(photo_res.page, 2);
    assert_eq!(photo_res.total_results, 250);
    assert!(photo_res.has_next);
    assert_eq!(photo_res.items.len(), 1);
    let p = &photo_res.items[0];
    assert_eq!(p.id, 12345);
    assert_eq!(p.kind, PexelsMediaKind::Photos);
    assert_eq!(p.creator, "Jane Doe");
    assert_eq!(p.title, "Golden sunset over ocean");
    assert_eq!(p.file_ext, "jpg");
    assert!(p.download_url.contains("w=1880"));
    assert!(p.thumbnail_url.contains("w=350"));

    // Video payload containing SD (640x360), HD 720p (1280x720), Full HD (1920x1080), and 4K (3840x2160).
    // Must pick 1920x1080 MP4 — NOT 4K!
    let videos_json = r#"{
      "page": 1,
      "per_page": 12,
      "total_results": 40,
      "videos": [
        {
          "id": 98765,
          "width": 3840,
          "height": 2160,
          "duration": 14,
          "url": "https://www.pexels.com/video/neon-city-98765/",
          "image": "https://images.pexels.com/videos/98765/thumb.jpg",
          "user": { "name": "Alex Rivera" },
          "video_files": [
            { "quality": "sd",  "file_type": "video/mp4", "width": 640,  "height": 360,  "link": "https://cdn.example/sd.mp4" },
            { "quality": "uhd", "file_type": "video/mp4", "width": 3840, "height": 2160, "link": "https://cdn.example/4k.mp4" },
            { "quality": "hd",  "file_type": "video/mp4", "width": 1280, "height": 720,  "link": "https://cdn.example/720p.mp4" },
            { "quality": "hd",  "file_type": "video/mp4", "width": 1920, "height": 1080, "link": "https://cdn.example/1080p.mp4" }
          ]
        }
      ]
    }"#;

    let video_res = parse_videos_response(videos_json).expect("parse videos");
    assert!(!video_res.has_next);
    assert_eq!(video_res.items.len(), 1);
    let v = &video_res.items[0];
    assert_eq!(v.id, 98765);
    assert_eq!(v.kind, PexelsMediaKind::Videos);
    assert_eq!(v.creator, "Alex Rivera");
    assert_eq!(v.duration_sec, Some(14));
    assert_eq!(v.width, 1920);
    assert_eq!(v.height, 1080);
    assert_eq!(v.download_url, "https://cdn.example/1080p.mp4");
    assert_eq!(v.file_ext, "mp4");

    // When only 720p + 4K exist, still avoid 4K and pick 720p!
    let only_720_and_4k = vec![
        pexels::RawVideoFile {
            quality: "uhd".to_string(),
            file_type: "video/mp4".to_string(),
            width: Some(3840),
            height: Some(2160),
            link: "https://cdn.example/4k.mp4".to_string(),
        },
        pexels::RawVideoFile {
            quality: "hd".to_string(),
            file_type: "video/mp4".to_string(),
            width: Some(1280),
            height: Some(720),
            link: "https://cdn.example/720p.mp4".to_string(),
        },
    ];
    assert_eq!(
        select_best_video_file(&only_720_and_4k).unwrap().link,
        "https://cdn.example/720p.mp4"
    );

    // Offline guard: empty API key or query fails immediately without network calls.
    assert!(matches!(
        search_pexels("  ", PexelsMediaKind::Photos, "cat", 1, 12),
        Err(PexelsError::MissingApiKey)
    ));
    assert!(matches!(
        search_pexels("key", PexelsMediaKind::Photos, "  ", 1, 12),
        Err(PexelsError::EmptyQuery)
    ));
}

#[test]
fn pexels_cache_path_resolution_is_deterministic_under_mosyn_media_cache() {
    let base = std::path::Path::new("C:\\Users\\demo\\AppData\\Local\\Mosyn");
    let cache_dir = pexels_cache_dir_from_root(base);
    assert_eq!(
        cache_dir,
        base.join("media_cache").join("pexels")
    );

    let resolved = resolve_pexels_cache_dir().expect("resolve pexels cache dir");
    assert!(
        resolved.ends_with(std::path::Path::new("media_cache").join("pexels")),
        "unexpected cache dir: {}",
        resolved.display()
    );
    let resolved_str = resolved.to_string_lossy().to_lowercase();
    assert!(
        resolved_str.contains("mosyn"),
        "expected Mosyn directory in cache path: {resolved_str}"
    );

    let photo = PexelsItem {
        id: 42,
        kind: PexelsMediaKind::Photos,
        title: "Test".to_string(),
        creator: "Creator".to_string(),
        page_url: String::new(),
        width: 1920,
        height: 1080,
        duration_sec: None,
        thumbnail_url: String::new(),
        download_url: String::new(),
        file_ext: "../evil.png".to_string(), // sanitized cleanly
    };
    let path = cached_item_path(&cache_dir, &photo);
    assert_eq!(path.file_name().unwrap().to_str().unwrap(), "photo_42.evilpng");
    assert_eq!(path.parent().unwrap(), cache_dir);
}

#[test]
fn audio_filter_complex_offset_handles_six_clips() {
    let clips: Vec<ExportAudioClip> = (0..6)
        .map(|i| ExportAudioClip {
            path: std::path::PathBuf::from(format!("clip_{i}.wav")),
            start_ms: i * 1000,
            in_ms: 0,
            duration_ms: 1500,
            gain: 1.0,
            fade_in_ms: if i == 0 { 300 } else { 0 },
            fade_out_ms: if i == 0 { 400 } else { 0 },
        })
        .collect();

    let m4a_filter = build_audio_filter_complex_with_offset(&clips, 10_000, 0);
    for i in 0..6 {
        assert!(
            m4a_filter.contains(&format!("[{i}:a]")),
            "expected [{i}:a] in m4a filter: {m4a_filter}"
        );
    }
    assert!(m4a_filter.contains("afade=t=in:st=0:d=0.300"), "expected fade-in: {m4a_filter}");
    assert!(m4a_filter.contains("afade=t=out:st=1.100:d=0.400"), "expected fade-out: {m4a_filter}");
    assert!(m4a_filter.contains("amix=inputs=6"));

    let mux_filter = build_audio_filter_complex(&clips, 10_000);
    for i in 1..=6 {
        assert!(
            mux_filter.contains(&format!("[{i}:a]")),
            "expected [{i}:a] in mux filter: {mux_filter}"
        );
    }
    assert!(!mux_filter.contains("[0:a]"));
}
