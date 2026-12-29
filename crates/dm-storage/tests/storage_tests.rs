use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;

use dm_core::{Scene, SceneElement, SceneElementType, SCHEMA_VERSION};
use dm_storage::*;
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

#[test]
fn app_config_roundtrip_and_recent_media() {
    let dir = TempDir::new().expect("tempdir");
    let cfg_path = dir.path().join("config.toml");

    // Missing file returns defaults.
    let defaults = AppConfig::load(&cfg_path).expect("default config");
    assert_eq!(defaults, AppConfig::default());

    let mut cfg = AppConfig::default();
    cfg.low_quality_preview = true;
    cfg.controlpad_accel = true;
    cfg.theme = UiTheme::Desaturated;
    cfg.thumb_bounds = ThumbBoundsMode::Scene;
    cfg.audio_resampler = AudioResampler::SincHigh;
    cfg.recent_media_size = 2;
    cfg.push_recent_media("a.mp4");
    cfg.push_recent_media("b.png");
    cfg.push_recent_media("a.mp4");
    cfg.push_recent_media("c.wav");
    assert_eq!(cfg.recent_media, vec!["c.wav", "a.mp4"]);

    cfg.save(&cfg_path).expect("save config");
    let loaded = AppConfig::load(&cfg_path).expect("load config");
    assert_eq!(loaded, cfg);

    // Ensure no lingering temp files remain after atomic write.
    let entries: Vec<_> = fs::read_dir(dir.path())
        .expect("read_dir")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(entries, vec!["config.toml".to_string()]);
}

#[test]
fn dmproj_bundle_roundtrip_with_embedded_assets() {
    let dir = TempDir::new().expect("tempdir");
    let bundle_path = dir.path().join("sample.dmproj");

    let mut scene = Scene::new("Motion Reel", 1080, 1920, 6000, 8000);
    scene.modified_epoch_ms = 1_700_000_000_000;
    scene
        .elements
        .push(SceneElement::new(1, "Hero Shape", SceneElementType::Shape));

    let mut assets = BTreeMap::new();
    assets.insert("images/logo.png".to_string(), b"fake-png-bytes".to_vec());
    assets.insert("audio/beat.wav".to_string(), b"fake-wav-bytes".to_vec());

    save_bundle(&bundle_path, &scene, &assets).expect("save bundle");

    let loaded = load_bundle(&bundle_path).expect("load bundle");
    assert_eq!(loaded.manifest.schema_version, SCHEMA_VERSION);
    assert_eq!(loaded.scene, scene);
    assert_eq!(loaded.assets, assets);

    let extract_dir = dir.path().join("extracted_assets");
    let count = extract_assets_to(&bundle_path, &extract_dir).expect("extract assets");
    assert_eq!(count, 2);
    assert_eq!(
        fs::read(extract_dir.join("images").join("logo.png")).expect("read logo"),
        b"fake-png-bytes"
    );
}

#[test]
fn schema_migration_v0_to_current_and_rejects_future_version() {
    let dir = TempDir::new().expect("tempdir");
    let legacy_path = dir.path().join("legacy_v0.dmproj");

    let legacy_manifest = serde_json::json!({
        "schema_version": 0,
        "app_name": "Desktop Motion Studio",
        "created_epoch_ms": 100
    });
    let legacy_scene = serde_json::json!({
        "id": uuid::Uuid::new_v4().to_string(),
        "title": "Old Project",
        "width": 1280,
        "height": 720,
        "fps": 29.97,
        "total_time_ms": 5000,
        "background": { "r": 0.0, "g": 0.0, "b": 0.0, "a": 1.0 }
    });

    {
        let file = File::create(&legacy_path).expect("create legacy zip");
        let mut zip = ZipWriter::new(file);
        let opts = SimpleFileOptions::default();
        zip.start_file(BUNDLE_MANIFEST_NAME, opts).unwrap();
        zip.write_all(legacy_manifest.to_string().as_bytes()).unwrap();
        zip.start_file(BUNDLE_SCENE_NAME, opts).unwrap();
        zip.write_all(legacy_scene.to_string().as_bytes()).unwrap();
        zip.finish().unwrap();
    }

    let loaded = load_bundle(&legacy_path).expect("migrate legacy bundle");
    assert_eq!(loaded.scene.format_version, SCHEMA_VERSION);
    assert_eq!(loaded.scene.title, "Old Project");
    assert_eq!(loaded.scene.frames_per_hundred_seconds, 2997);
    assert_eq!(loaded.scene.export_width, 1280);
    assert_eq!(loaded.scene.export_height, 720);

    // Future version must be rejected cleanly.
    let future_err = migrate_scene_value(serde_json::json!({}), SCHEMA_VERSION + 5);
    assert!(matches!(
        future_err,
        Err(StorageError::UnsupportedSchemaVersion { .. })
    ));
}

#[test]
fn rejects_zip_slip_and_unsafe_paths() {
    for bad in [
        "../outside.txt",
        "assets/../../escape.png",
        "/etc/passwd",
        "\\windows\\system32\\evil.dll",
        "C:\\Windows\\evil.txt",
        "assets\\..\\..\\bad.txt",
        "",
        "good\0evil.txt",
    ] {
        assert!(
            matches!(sanitize_relative_path(bad), Err(StorageError::UnsafePath(_))),
            "expected UnsafePath for '{bad}'"
        );
    }

    // Craft a malicious ZIP archive containing a traversal entry.
    let dir = TempDir::new().expect("tempdir");
    let bad_zip = dir.path().join("malicious.dmproj");
    {
        let file = File::create(&bad_zip).expect("create bad zip");
        let mut zip = ZipWriter::new(file);
        let opts = SimpleFileOptions::default();
        zip.start_file("assets/../../evil.txt", opts).unwrap();
        zip.write_all(b"pwn").unwrap();
        zip.finish().unwrap();
    }

    assert!(matches!(
        load_bundle(&bad_zip),
        Err(StorageError::UnsafePath(_))
    ));
    let out_dir = dir.path().join("out");
    assert!(matches!(
        extract_assets_to(&bad_zip, &out_dir),
        Err(StorageError::UnsafePath(_))
    ));
    assert!(!dir.path().join("evil.txt").exists());
}

#[test]
fn project_index_crud_duplicate_and_search() {
    let dir = TempDir::new().expect("tempdir");
    let paths = AppPaths::from_roots(dir.path(), dir.path(), dir.path());
    paths.ensure_all().expect("ensure dirs");

    let mut scene = Scene::new("Intro Video", 1920, 1080, 3000, 6000);
    scene.modified_epoch_ms = 1000;
    let p1 = paths
        .projects_dir
        .join(format!("{}.dmproj", scene.id.simple()));
    save_bundle(&p1, &scene, &BTreeMap::new()).expect("save p1");
    let size = fs::metadata(&p1).expect("meta").len();

    let mut index = ProjectIndex::new();
    index.upsert(ProjectSummary::from_scene(&scene, p1.clone(), size));
    index.save(&paths.index_file).expect("save index");

    let mut loaded_index = ProjectIndex::load(&paths.index_file).expect("load index");
    assert_eq!(loaded_index.projects.len(), 1);

    loaded_index
        .rename(scene.id, "Intro Video v2")
        .expect("rename");
    assert_eq!(loaded_index.search("v2").len(), 1);

    let dup = loaded_index
        .duplicate(scene.id, &paths.projects_dir, "Intro Copy", 2000)
        .expect("duplicate");
    assert_ne!(dup.id, scene.id);
    assert!(dup.file_path.exists());
    // Most recently modified project sorts first.
    assert_eq!(loaded_index.projects[0].id, dup.id);

    loaded_index.delete(dup.id, true).expect("delete dup");
    assert!(!dup.file_path.exists());
    assert_eq!(loaded_index.projects.len(), 1);
}

#[test]
fn cache_manager_reports_size_and_clears_files() {
    let dir = TempDir::new().expect("tempdir");
    let cache = CacheManager::new(dir.path().join("cache"));
    cache.ensure_dirs().expect("ensure cache dirs");

    fs::write(cache.thumbnails_dir.join("t1.png"), vec![1_u8; 256]).expect("write thumb");
    fs::create_dir_all(cache.export_cache_dir.join("nested")).expect("mkdir nested");
    fs::write(
        cache.export_cache_dir.join("nested").join("tmp.raw"),
        vec![2_u8; 512],
    )
    .expect("write export cache");

    assert_eq!(cache.thumbnails_size_bytes().expect("thumb size"), 256);
    assert_eq!(cache.export_cache_size_bytes().expect("export size"), 512);
    assert_eq!(cache.total_size_bytes().expect("total size"), 768);

    let freed_export = cache.clear_export_cache().expect("clear export");
    assert_eq!(freed_export, 512);
    assert_eq!(cache.export_cache_size_bytes().expect("export size after"), 0);
    assert_eq!(cache.thumbnails_size_bytes().expect("thumb intact"), 256);

    let freed_all = cache.clear_all().expect("clear all");
    assert_eq!(freed_all, 256);
    assert_eq!(cache.total_size_bytes().expect("total zero"), 0);
}

#[test]
fn effect_registry_loads_all_72_original_effects_and_presets_roundtrip() {
    let effects_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("effects");
    let reg = EffectRegistry::load_from_dir(&effects_dir).expect("load effects dir");
    assert_eq!(reg.len(), 80, "expected 80 built-in effect schemas across 9 categories");
    assert_eq!(reg.search("", Some(dm_core::EffectCategory::Other)).len(), 8);
    assert_eq!(reg.search("", Some(dm_core::EffectCategory::Color)).len(), 15);
    assert_eq!(reg.search("", Some(dm_core::EffectCategory::Blur)).len(), 8);
    assert_eq!(reg.search("", Some(dm_core::EffectCategory::Distort)).len(), 12);
    assert_eq!(reg.search("", Some(dm_core::EffectCategory::Transform)).len(), 8);
    assert_eq!(reg.search("", Some(dm_core::EffectCategory::Stylize)).len(), 10);
    assert_eq!(reg.search("", Some(dm_core::EffectCategory::Procedural)).len(), 8);
    assert_eq!(reg.search("", Some(dm_core::EffectCategory::Matte)).len(), 7);
    assert_eq!(reg.search("", Some(dm_core::EffectCategory::Repeat)).len(), 4);
    assert!(!reg.search("wave", None).is_empty());
    assert!(!reg.search("stylize", None).is_empty());
    assert!(!reg.search("kaleidoscope", None).is_empty());

    let mut cfg = AppConfig::default();
    cfg.push_recent_effect("stylize_glow");
    cfg.push_recent_effect("repeat_echo");
    assert_eq!(cfg.recent_effects[0], "repeat_echo");
    assert!(cfg.toggle_favorite_effect("stylize_glow"));
    assert!(!cfg.toggle_favorite_effect("stylize_glow"));

    let dir = TempDir::new().expect("tempdir");
    let preset_path = dir.path().join("glow_look.json");
    let preset = dm_core::EffectPreset {
        id: "p1".to_string(),
        name: "Glow Look".to_string(),
        effects: vec![dm_core::EffectRef {
            instance_id: 1,
            effect_id: "color_exposure".to_string(),
            enabled: true,
            params: BTreeMap::new(),
        }],
    };
    save_effect_preset(&preset_path, &preset).expect("save preset");
    let loaded = load_effect_preset(&preset_path).expect("load preset");
    assert_eq!(loaded, preset);
    let listed = list_effect_presets(dir.path()).expect("list presets");
    assert_eq!(listed.len(), 1);
}

#[test]
fn font_manager_validates_imports_and_bundles_in_dmproj() {
    let dir = TempDir::new().expect("tempdir");
    let fonts_dir = dir.path().join("fonts");
    let mut mgr = FontManager::load(&fonts_dir);

    // Reject corrupt / non-font payloads without panicking.
    assert!(validate_font_bytes(b"").is_err());
    assert!(validate_font_bytes(b"not a font file!").is_err());
    assert!(mgr.import_font_bytes("evil.ttf", b"garbage").is_err());
    assert!(mgr.import_font_bytes("../traversal.ttf", b"garbage").is_err());
    assert!(mgr.import_font_bytes("notes.txt", b"hello").is_err());

    // Build a valid minimal SFNT TTF binary using the workspace's embedded lucide.ttf!
    let valid_ttf = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("assets")
            .join("fonts")
            .join("lucide.ttf"),
    )
    .expect("read embedded ttf");

    let entry = mgr
        .import_font_bytes("CustomTest.ttf", &valid_ttf)
        .expect("import valid ttf");
    assert!(entry.is_imported);
    assert!(entry.path.exists());

    // Bundle into .dmproj and restore on a fresh FontManager.
    let mut scene = Scene::new("Font Bundle Test", 1280, 720, 3000, 3000);
    let mut el = dm_core::SceneElement::new(1, "Headline", dm_core::SceneElementType::Text);
    if let Some(txt) = el.text.as_mut() {
        txt.font_family = entry.family.clone();
        txt.font_style = entry.style.clone();
    }
    scene.elements.push(el);

    let mut assets = BTreeMap::new();
    let bundled_count = collect_bundled_fonts(&scene, &mgr, &mut assets);
    assert_eq!(bundled_count, 1);

    let bundle_path = dir.path().join("portable.dmproj");
    save_bundle(&bundle_path, &scene, &assets).expect("save bundle");
    let loaded = load_bundle(&bundle_path).expect("load bundle");

    let other_fonts_dir = dir.path().join("other_fonts");
    let mut other_mgr = FontManager::load(&other_fonts_dir);
    let restored = restore_bundled_fonts(&loaded.assets, &mut other_mgr);
    assert_eq!(restored, 1);
    assert_eq!(other_mgr.imported.len(), 1);

    // Delete imported font cleanly.
    mgr.delete_imported(&entry.id).expect("delete imported font");
    assert!(!entry.path.exists());
}

#[test]
fn font_manager_loads_curated_builtin_pack_and_ignores_lucide() {
    let builtin_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("fonts");
    let dir = TempDir::new().expect("tempdir");
    let mut mgr = FontManager::load(dir.path().join("user_fonts"));
    let loaded = mgr.load_builtin_from_dir(&builtin_dir);
    assert_eq!(loaded, 23, "expected 23 curated SIL OFL font files");

    // Ensure lucide.ttf at root is never loaded as a text font.
    assert!(mgr
        .builtin
        .iter()
        .all(|f| !f.file_name.to_lowercase().contains("lucide")));

    // Check all 5 curated categories are populated.
    for (cat, expected_min) in [
        (FontCategory::Sans, 4),
        (FontCategory::Display, 4),
        (FontCategory::Serif, 2),
        (FontCategory::Script, 2),
        (FontCategory::Mono, 2),
    ] {
        let count = mgr.builtin.iter().filter(|f| f.category == cat).count();
        assert!(
            count >= expected_min,
            "expected at least {expected_min} fonts in {cat:?}, got {count}"
        );
    }

    // Verify 14 unique font families.
    let mut families = std::collections::BTreeSet::new();
    for f in &mgr.builtin {
        families.insert(f.family.clone());
    }
    assert_eq!(
        families.len(),
        14,
        "expected 14 unique curated families, got {families:?}"
    );

    // Ensure built-in fonts used by a Text layer are bundled into .dmproj.
    let sample = mgr
        .builtin
        .iter()
        .find(|f| f.category == FontCategory::Display)
        .expect("display font")
        .clone();
    let mut scene = Scene::new("Builtin Font Bundle", 1280, 720, 3000, 3000);
    let mut el = dm_core::SceneElement::new(1, "Title", dm_core::SceneElementType::Text);
    if let Some(txt) = el.text.as_mut() {
        txt.font_family = sample.family.clone();
        txt.font_style = sample.style.clone();
    }
    scene.elements.push(el);
    let mut assets = BTreeMap::new();
    assert_eq!(collect_bundled_fonts(&scene, &mgr, &mut assets), 1);

    // Config favorites & recents round-trip.
    let mut cfg = AppConfig::default();
    cfg.push_recent_font(&sample.id);
    assert_eq!(cfg.recent_fonts, vec![sample.id.clone()]);
    assert!(cfg.toggle_favorite_font(&sample.id));
    assert!(!cfg.toggle_favorite_font(&sample.id));
}

#[test]
fn migrate_legacy_desktop_motion_roots_is_non_destructive_and_rewrites_index_paths() {
    let dir = TempDir::new().expect("tempdir");
    let legacy = AppPaths::from_roots(
        &dir.path().join("legacy_cfg"),
        &dir.path().join("legacy_data"),
        &dir.path().join("legacy_cache"),
    );
    let current = AppPaths::from_roots(
        &dir.path().join("new_cfg"),
        &dir.path().join("new_data"),
        &dir.path().join("new_cache"),
    );
    legacy.ensure_all().expect("legacy dirs");

    let mut cfg = AppConfig::default();
    cfg.theme = UiTheme::Desaturated;
    cfg.save(&legacy.config_file).expect("save legacy cfg");

    let scene = Scene::new("Old Reel", 1280, 720, 3000, 4000);
    let old_bundle = legacy
        .projects_dir
        .join(format!("{}.dmproj", scene.id.simple()));
    save_bundle(&old_bundle, &scene, &BTreeMap::new()).expect("save legacy bundle");
    let mut idx = ProjectIndex::new();
    idx.upsert(ProjectSummary::from_scene(&scene, old_bundle.clone(), 123));
    idx.save(&legacy.index_file).expect("save legacy index");

    let old_font = legacy.fonts_dir.join("Custom.ttf");
    fs::write(&old_font, b"font-bytes").expect("write legacy font");

    let copied = migrate_legacy_roots(&legacy, &current);
    assert!(copied >= 4, "expected config, bundle, index, and font copied");

    // Legacy folder stays intact!
    assert!(legacy.config_file.exists());
    assert!(old_bundle.exists());
    assert!(old_font.exists());

    // New folder has migrated files and rewritten index path pointing to new_data/projects
    let migrated_cfg = AppConfig::load(&current.config_file).expect("load new cfg");
    assert_eq!(migrated_cfg.theme, UiTheme::Desaturated);
    let migrated_idx = ProjectIndex::load(&current.index_file).expect("load new index");
    assert_eq!(migrated_idx.projects.len(), 1);
    let expected_new_bundle = current
        .projects_dir
        .join(format!("{}.dmproj", scene.id.simple()));
    assert_eq!(migrated_idx.projects[0].file_path, expected_new_bundle);
    assert!(expected_new_bundle.exists());
    assert!(current.fonts_dir.join("Custom.ttf").exists());

    // Second run must NOT overwrite modified target config.toml.
    let mut modified_cfg = migrated_cfg.clone();
    modified_cfg.theme = UiTheme::Dark;
    modified_cfg.save(&current.config_file).expect("save modified cfg");
    assert_eq!(migrate_legacy_roots(&legacy, &current), 0);
    assert_eq!(
        AppConfig::load(&current.config_file).expect("reload").theme,
        UiTheme::Dark
    );
}
