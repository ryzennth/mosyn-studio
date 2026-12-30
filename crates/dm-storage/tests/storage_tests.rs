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

#[test]
fn xml_template_full_roundtrip_multi_layer_keyframes_effects_and_groups() {
    use dm_core::{
        BlendingMode, Color, Easing, EdgeDecoration, EdgeDecorationDirection, EdgeDecorationType,
        EffectParamValue, EffectRef, FillType, GradientFill, GradientStop, GradientType,
        GroupMode, Keyable, Keyframe, LiveShapeKind, LiveShapeRef, SceneBookmark,
        StyledTextAlign, TextCaseTransform, TypewriterUnit, Vec2, Vec3,
    };

    let mut scene = Scene::new("Template Showcase", 1920, 1080, 6000, 6000);
    scene.auto_duration = false;
    scene.background = Color::rgba(0.08, 0.09, 0.12, 1.0);
    scene.modified_epoch_ms = 1_750_000_000_000;
    scene.bookmarks.insert(
        1500,
        SceneBookmark {
            time_ms: 1500,
            label: "Drop".to_string(),
        },
    );

    // Layer 1 (top / frontmost): Text layer with typewriter, bg pill, XML-special chars, and effect
    let mut text_el = SceneElement::new(1, "Hero <Title> & Co", SceneElementType::Text);
    text_el.blending_mode = BlendingMode::Screen;
    text_el.transform.location.set_keyframe(
        Keyframe::new(Vec3::new(100.0, -50.0, 0.0), 0.0).with_easing(Easing::CubicBezier {
            x1: 0.25,
            y1: 0.1,
            x2: 0.25,
            y2: 1.0,
        }),
        0.5,
    ).unwrap();
    text_el.transform.rotation.set_keyframe(
        Keyframe::new(45.0, 1000.0).with_easing(Easing::Reversed {
            inner: Box::new(Easing::Bounce {
                bounces: 3,
                damping: 0.65,
            }),
        }),
        0.5,
    ).unwrap();
    if let Some(txt) = text_el.text.as_mut() {
        txt.content = "Line 1 & <2>\n\"Quoted\"!".to_string();
        txt.font_family = "Inter".to_string();
        txt.font_style = "Bold".to_string();
        txt.align = StyledTextAlign::Center;
        txt.case_transform = TextCaseTransform::TitleCase;
        txt.bg_highlight_enabled = true;
        txt.typewriter_enabled = true;
        txt.typewriter_unit = TypewriterUnit::Word;
        txt.size.set_keyframe(Keyframe::new(96.0, 500.0), 0.5).unwrap();
    }
    let mut fx_params = BTreeMap::new();
    let mut exp = Keyable::constant(0.5);
    exp.set_keyframe(Keyframe::new(1.25, 400.0).with_easing(Easing::Elastic {
        amplitude: 1.2,
        period: 0.3,
    }), 0.5).unwrap();
    fx_params.insert("exposure".to_string(), EffectParamValue::Float(exp));
    fx_params.insert("enabled_flag".to_string(), EffectParamValue::Bool(true));
    fx_params.insert("mode".to_string(), EffectParamValue::Int(2));
    fx_params.insert("tint".to_string(), EffectParamValue::Color(Keyable::constant(Color::rgba(0.2, 0.4, 0.8, 1.0))));
    text_el.effects.push(EffectRef {
        instance_id: 1,
        effect_id: "color_exposure".to_string(),
        enabled: true,
        params: fx_params,
    });

    // Layer 2: Shape with LiveShape, GradientFill, EdgeDecoration stroke
    let mut shape_el = SceneElement::new(2, "Star Badge", SceneElementType::Shape);
    shape_el.fill_type = FillType::Gradient;
    shape_el.blending_mode = BlendingMode::Overlay;
    shape_el.fill_gradient = Some(GradientFill {
        gradient_type: GradientType::Radial,
        start: Keyable::constant(Vec2::new(0.0, 0.0)),
        end: Keyable::constant(Vec2::new(0.5, 0.5)),
        stops: vec![
            GradientStop { offset: 0.0, color: Color::WHITE },
            GradientStop { offset: 1.0, color: Color::rgba(0.9, 0.2, 0.5, 1.0) },
        ],
    });
    let mut ls_params = BTreeMap::new();
    ls_params.insert("points".to_string(), Keyable::constant(6.0));
    shape_el.live_shape = Some(LiveShapeRef {
        kind: LiveShapeKind::Star,
        params: ls_params,
    });
    shape_el.stroke = Some(Keyable::constant(EdgeDecoration {
        decoration_type: EdgeDecorationType::Stroke,
        direction: EdgeDecorationDirection::Outer,
        enabled: true,
        color: Color::BLACK,
        alpha: 0.9,
        size: 6.0,
        hardness: 0.8,
        offset: Vec2::ZERO,
        ..EdgeDecoration::default()
    }));

    // Layer 3: Mask Group containing 2 nested children
    let mut group_el = SceneElement::new(3, "Masked Card", SceneElementType::Scene);
    group_el.group_mode = GroupMode::Mask;
    let mut nested = Scene::new("Masked Card", 1920, 1080, 6000, 6000);
    nested.elements.push(SceneElement::new(10, "Mask Shape", SceneElementType::Shape));
    nested.elements.push(SceneElement::new(11, "Content Shape", SceneElementType::Shape));
    group_el.nested_scene = Some(Box::new(nested));

    scene.elements = vec![text_el, shape_el, group_el];

    let xml = export_scene_to_xml(&scene).expect("export xml");
    assert!(xml.contains("<mosyn-template version=\"1\">"));
    let parsed = import_scene_from_xml(&xml).expect("import xml");
    assert_eq!(parsed, scene);

    // Verify file save/load round-trip via atomic write.
    let dir = TempDir::new().expect("tempdir");
    let xml_path = dir.path().join("template.xml");
    save_xml_template(&xml_path, &scene).expect("save xml template");
    let loaded = load_xml_template(&xml_path).expect("load xml template");
    assert_eq!(loaded, scene);
}

#[test]
fn xml_template_rejects_malformed_xxe_nan_and_excessive_nesting() {
    // 1. Malformed / unclosed XML
    assert!(matches!(
        import_scene_from_xml("<mosyn-template version=\"1\"><scene>"),
        Err(StorageError::XmlParse(_))
    ));

    // 2. Wrong root element
    assert!(matches!(
        import_scene_from_xml("<evil version=\"1\"/>"),
        Err(StorageError::XmlParse(_))
    ));

    // 3. Unsupported future version
    assert!(matches!(
        import_scene_from_xml("<mosyn-template version=\"99\"><scene/></mosyn-template>"),
        Err(StorageError::UnsupportedSchemaVersion { found: 99, .. })
    ));

    // 4. XXE / DOCTYPE forbidden
    let xxe = r#"<?xml version="1.0"?>
<!DOCTYPE foo [ <!ENTITY xxe SYSTEM "file:///etc/passwd"> ]>
<mosyn-template version="1"><scene title="&xxe;"/></mosyn-template>"#;
    assert!(matches!(
        import_scene_from_xml(xxe),
        Err(StorageError::XmlParse(_))
    ));

    // 5. NaN / Inf numeric rejection
    let nan_xml = r#"<mosyn-template version="1">
      <scene width="1920" height="1080" fps_num="3000" duration_ms="5000">
        <layers>
          <layer id="1" type="shape">
            <transform>
              <rotation value="NaN"/>
            </transform>
          </layer>
        </layers>
      </scene>
    </mosyn-template>"#;
    assert!(matches!(
        import_scene_from_xml(nan_xml),
        Err(StorageError::XmlInvalidValue { .. })
    ));

    let inf_xml = nan_xml.replace("NaN", "inf");
    assert!(matches!(
        import_scene_from_xml(&inf_xml),
        Err(StorageError::XmlInvalidValue { .. })
    ));

    // 6. Excessive nesting depth (XML bomb guard)
    let mut deep = String::from("<mosyn-template version=\"1\">");
    for _ in 0..80 {
        deep.push_str("<x>");
    }
    for _ in 0..80 {
        deep.push_str("</x>");
    }
    deep.push_str("</mosyn-template>");
    assert!(matches!(
        import_scene_from_xml(&deep),
        Err(StorageError::XmlLimitExceeded(_))
    ));

    // 7. Oversized file rejected before parsing
    let dir = TempDir::new().expect("tempdir");
    let big_path = dir.path().join("huge.xml");
    let f = File::create(&big_path).expect("create huge");
    f.set_len((MAX_XML_BYTES + 1024) as u64).expect("set_len");
    assert!(matches!(
        load_xml_template(&big_path),
        Err(StorageError::XmlLimitExceeded(_))
    ));
}

#[test]
fn portable_collect_assets_relative_paths_and_relink_missing_media() {
    use dm_core::MediaInfo;

    let dir = TempDir::new().expect("tempdir");
    let ext_a = dir.path().join("external_a");
    let ext_b = dir.path().join("external_b");
    let proj_dir = dir.path().join("my_project");
    fs::create_dir_all(&ext_a).unwrap();
    fs::create_dir_all(&ext_b).unwrap();
    fs::create_dir_all(&proj_dir).unwrap();

    // Two external files with the same filename to verify safe deduplication.
    let img1 = ext_a.join("hero.png");
    let img2 = ext_b.join("hero.png");
    let aud1 = ext_a.join("bgm.wav");
    let font1 = ext_a.join("custom.ttf");
    fs::write(&img1, b"png-1").unwrap();
    fs::write(&img2, b"png-2").unwrap();
    fs::write(&aud1, b"wav-1").unwrap();
    fs::write(&font1, b"ttf-1").unwrap();

    let mut scene = Scene::new("Portable Test", 1280, 720, 3000, 5000);
    let mut el1 = SceneElement::new(1, "Img 1", SceneElementType::Shape);
    el1.fill_media = Some(img1.to_string_lossy().to_string());
    let mut el2 = SceneElement::new(2, "Img 2", SceneElementType::Shape);
    el2.fill_media = Some(img2.to_string_lossy().to_string());
    let mut el3 = SceneElement::new(3, "Audio", SceneElementType::Audio);
    el3.audio_src = Some(aud1.to_string_lossy().to_string());

    // Nested group holding a missing media reference.
    let mut nested = Scene::new("Group", 1280, 720, 3000, 5000);
    let mut missing_el = SceneElement::new(10, "Missing Clip", SceneElementType::Shape);
    missing_el.fill_media = Some("C:\\nonexistent\\gone.mp4".to_string());
    nested.elements.push(missing_el);
    let mut grp = SceneElement::new(4, "Nested Group", SceneElementType::Scene);
    grp.nested_scene = Some(Box::new(nested));

    scene.media_info.insert(
        img1.to_string_lossy().to_string(),
        MediaInfo {
            path: img1.to_string_lossy().to_string(),
            width: 100,
            height: 100,
            duration_ms: 0,
            has_audio: false,
            has_video: false,
        },
    );
    scene.elements = vec![el1, el2, el3, grp];

    let report = collect_assets_into_dir(&mut scene, &proj_dir, &[font1]).expect("collect assets");
    assert_eq!(report.copied_media, 3);
    assert_eq!(report.copied_fonts, 1);
    assert_eq!(report.rewritten_refs, 3);
    assert_eq!(report.skipped_missing, vec!["C:\\nonexistent\\gone.mp4".to_string()]);

    assert_eq!(scene.elements[0].fill_media.as_deref(), Some("assets/hero.png"));
    assert_eq!(scene.elements[1].fill_media.as_deref(), Some("assets/hero_1.png"));
    assert_eq!(scene.elements[2].audio_src.as_deref(), Some("assets/bgm.wav"));
    assert!(proj_dir.join("assets").join("hero.png").is_file());
    assert!(proj_dir.join("assets").join("hero_1.png").is_file());
    assert!(proj_dir.join("assets").join("bgm.wav").is_file());
    assert!(proj_dir.join("assets").join("fonts").join("custom.ttf").is_file());

    // Resolve relative path cleanly.
    assert!(resolve_media_path("assets/hero.png", Some(&proj_dir)).is_file());

    // Only the nested missing clip should be flagged.
    let missing = find_missing_media(&scene, Some(&proj_dir));
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].element_id, 10);

    // Relink missing clip to an existing collected file and confirm zero missing media remain.
    let updated = relink_media_path(&mut scene, "C:\\nonexistent\\gone.mp4", "assets/hero.png");
    assert_eq!(updated, 1);
    assert!(find_missing_media(&scene, Some(&proj_dir)).is_empty());

    // No-op file dialog trait stub returns None cleanly.
    let noop = NoopFileDialogProvider;
    assert!(noop.pick_open_file("Any", &["png"]).is_none());
    assert!(noop.pick_save_file("a.png", "PNG", &["png"]).is_none());
}

#[test]
fn autosave_snapshot_roundtrip_and_preview_scale_config() {
    let dir = TempDir::new().expect("tempdir");
    let cfg_path = dir.path().join("config.toml");

    let mut cfg = AppConfig::default();
    assert_eq!(cfg.preview_scale, PreviewScale::Full);
    assert!(!cfg.touch_friendly_targets);
    cfg.preview_scale = PreviewScale::Quarter;
    cfg.touch_friendly_targets = true;
    cfg.save(&cfg_path).expect("save config");

    let loaded_cfg = AppConfig::load(&cfg_path).expect("load config");
    assert_eq!(loaded_cfg.preview_scale, PreviewScale::Quarter);
    assert_eq!(loaded_cfg.preview_scale.factor(), 0.25);
    assert!(loaded_cfg.touch_friendly_targets);

    // Autosave snapshot lives separate from the user's original `.dmproj`.
    let autosave_dir = autosave_dir_from_root(dir.path());
    assert!(autosave_dir.ends_with("autosave"));
    let original = dir.path().join("user_project.dmproj");
    let orig_scene = Scene::new("Original", 1280, 720, 3000, 4000);
    save_bundle(&original, &orig_scene, &BTreeMap::new()).expect("save original");
    let orig_bytes_before = fs::read(&original).unwrap();

    let mut dirty_scene = orig_scene.clone();
    dirty_scene.elements.push(SceneElement::new(1, "Unsaved Layer", SceneElementType::Shape));
    let meta = write_autosave_snapshot(
        &autosave_dir,
        &dirty_scene,
        &BTreeMap::new(),
        Some(&original),
        1_750_000_000_000,
    )
    .expect("write autosave");
    assert_eq!(meta.scene_title, "Original");
    assert_eq!(fs::read(&original).unwrap(), orig_bytes_before, "original .dmproj must not be overwritten");

    let peek = peek_autosave_metadata(&autosave_dir).expect("peek metadata");
    assert_eq!(peek.original_bundle_path.as_deref(), Some(original.as_path()));
    let (_m, recovered) = load_latest_autosave(&autosave_dir).expect("load autosave");
    assert_eq!(recovered.scene.elements.len(), 1);
    assert_eq!(recovered.scene.elements[0].label, "Unsaved Layer");

    clear_autosave(&autosave_dir);
    assert!(peek_autosave_metadata(&autosave_dir).is_none());
}

#[test]
fn default_projects_dir_resolution_recent_cap_and_scan_sorted() {
    let dir = TempDir::new().expect("tempdir");
    let custom = dir.path().join("custom_projects");

    // 1. Resolution falls back cleanly when None or blank.
    let base = dm_storage::default_projects_dir();
    assert_eq!(dm_storage::resolve_default_projects_dir(None), base);
    assert_eq!(dm_storage::resolve_default_projects_dir(Some("   ")), base);
    assert_eq!(
        dm_storage::resolve_default_projects_dir(Some(custom.to_str().unwrap())),
        custom
    );

    // 2. ensure_default_projects_dir creates missing folder.
    let ensured =
        dm_storage::ensure_default_projects_dir(Some(custom.to_str().unwrap())).expect("ensure dir");
    assert!(ensured.is_dir());

    // 3. scan_projects_dir sorts newest-first and skips corrupt bundles.
    let mut s1 = Scene::new("Older", 1280, 720, 3000, 3000);
    s1.modified_epoch_ms = 1_000;
    let p1 = custom.join("older.dmproj");
    save_bundle(&p1, &s1, &BTreeMap::new()).expect("save older");

    let mut s2 = Scene::new("Newer", 1280, 720, 3000, 3000);
    s2.modified_epoch_ms = 9_000_000_000_000;
    let p2 = custom.join("newer.dmproj");
    save_bundle(&p2, &s2, &BTreeMap::new()).expect("save newer");

    fs::write(custom.join("broken.dmproj"), b"not a zip").expect("write broken");
    fs::write(custom.join("ignore.txt"), b"hello").expect("write txt");

    let scanned = dm_storage::scan_projects_dir(&custom);
    assert_eq!(scanned.len(), 2);
    assert_eq!(scanned[0].title, "Newer");
    assert_eq!(scanned[1].title, "Older");

    // 4. AppConfig::push_recent_project deduplicates case-insensitively and caps at 10.
    let mut cfg = AppConfig::default();
    for i in 0..14 {
        cfg.push_recent_project(format!("C:\\Projects\\p{i}.dmproj"));
    }
    assert_eq!(cfg.recent_projects.len(), AppConfig::MAX_RECENT_PROJECTS);
    assert_eq!(cfg.recent_projects[0], "C:\\Projects\\p13.dmproj");
    cfg.push_recent_project("c:\\projects\\p10.dmproj");
    assert_eq!(cfg.recent_projects.len(), AppConfig::MAX_RECENT_PROJECTS);
    assert_eq!(cfg.recent_projects[0].to_ascii_lowercase(), "c:\\projects\\p10.dmproj");
    cfg.remove_recent_project("C:\\Projects\\p10.dmproj");
    assert_eq!(cfg.recent_projects.len(), AppConfig::MAX_RECENT_PROJECTS - 1);
}
