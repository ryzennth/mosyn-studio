use std::collections::HashSet;

use dm_core::{
    BlendingMode, CBKnot, CompoundCubicBSpline, CubicBSpline, LiveShapeKind, LiveShapeRef, Scene,
    SceneElement, SceneElementType, StrokeCap, StrokeJoin, Vec2,
};
use dm_render::*;

fn validate_wgsl(name: &str, src: &str) {
    let module = naga::front::wgsl::parse_str(src)
        .unwrap_or_else(|e| panic!("WGSL parse failed for {name}: {}", e.emit_to_string(src)));
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    );
    validator
        .validate(&module)
        .unwrap_or_else(|e| panic!("WGSL validation failed for {name}: {e}"));
}

#[test]
fn all_wgsl_shaders_parse_and_validate() {
    validate_wgsl("base.wgsl", BASE_WGSL);
    validate_wgsl("blend.wgsl", BLEND_WGSL);
    validate_wgsl("edge_blur.wgsl", EDGE_BLUR_WGSL);
    validate_wgsl("kawase_blur.wgsl", KAWASE_BLUR_WGSL);
    validate_wgsl("present.wgsl", PRESENT_WGSL);
}

#[test]
fn blend_mode_ids_cover_0_to_28_uniquely() {
    let ids: HashSet<u32> = BlendingMode::ALL
        .iter()
        .map(|&m| blend_mode_id(m))
        .collect();
    assert_eq!(ids.len(), 29);
    for expected in 0..29_u32 {
        assert!(ids.contains(&expected), "missing shader ID {expected}");
    }
}

#[test]
fn vector_tessellation_generates_valid_meshes() {
    let rect = CompoundCubicBSpline {
        subpaths: vec![CubicBSpline {
            knots: vec![
                CBKnot {
                    position: Vec2::new(-50.0, -50.0),
                    ..Default::default()
                },
                CBKnot {
                    position: Vec2::new(50.0, -50.0),
                    ..Default::default()
                },
                CBKnot {
                    position: Vec2::new(50.0, 50.0),
                    ..Default::default()
                },
                CBKnot {
                    position: Vec2::new(-50.0, 50.0),
                    ..Default::default()
                },
            ],
            closed: true,
        }],
    };
    let filled = tessellate_spline_fill(&rect).expect("fill tessellate");
    assert!(!filled.is_empty());
    assert_eq!(filled.indices.len() % 3, 0);

    let stroked =
        tessellate_spline_stroke(&rect, 8.0, StrokeCap::Round, StrokeJoin::Round).expect("stroke");
    assert!(!stroked.is_empty());

    for kind in [
        LiveShapeKind::Circle,
        LiveShapeKind::RoundRect,
        LiveShapeKind::Triangle,
        LiveShapeKind::Poly,
        LiveShapeKind::Star,
        LiveShapeKind::Plus,
    ] {
        let mesh = tessellate_live_shape(
            &LiveShapeRef {
                kind,
                params: Default::default(),
            },
            120.0,
            120.0,
        )
        .expect("live shape tessellate");
        assert!(!mesh.is_empty(), "empty mesh for {kind:?}");
    }
}

fn approx(actual: [f32; 4], expected: [f32; 4], eps: f32, label: &str) {
    for i in 0..4 {
        assert!(
            (actual[i] - expected[i]).abs() <= eps,
            "{label} channel {i}: got {:.4}, expected {:.4} (full actual={actual:?}, expected={expected:?})",
            actual[i],
            expected[i]
        );
    }
}

#[test]
fn gpu_offscreen_blend_modes_and_scene_render() {
    let mut renderer = match OffscreenRenderer::new_headless() {
        Ok(r) => r,
        Err(RenderError::NoAdapter) => {
            eprintln!("Skipping GPU readback test: no compatible GPU adapter available.");
            return;
        }
        Err(e) => panic!("unexpected renderer init error: {e}"),
    };

    // Normal premultiplied Porter-Duff:
    // dst = (0.4, 0.0, 0.0, 0.5) [straight red 0.8 at 50%], src = (0.0, 0.5, 0.0, 0.5) [straight green 1.0 at 50%]
    // out = src + dst * (1 - 0.5) = (0.2, 0.5, 0.0, 0.75)
    let dst = [0.4, 0.0, 0.0, 0.5];
    let src = [0.0, 0.5, 0.0, 0.5];
    let normal = renderer
        .test_blend_colors(dst, src, BlendingMode::Normal, 1.0)
        .expect("normal blend");
    approx(normal, [0.2, 0.5, 0.0, 0.75], 0.01, "Normal");

    // Opaque Multiply: (0.8, 0.5, 0.2, 1.0) * (0.5, 0.4, 1.0, 1.0) = (0.4, 0.2, 0.2, 1.0)
    let mult = renderer
        .test_blend_colors(
            [0.8, 0.5, 0.2, 1.0],
            [0.5, 0.4, 1.0, 1.0],
            BlendingMode::Multiply,
            1.0,
        )
        .expect("multiply blend");
    approx(mult, [0.4, 0.2, 0.2, 1.0], 0.01, "Multiply");

    // Opaque Screen: 1 - (1 - d)(1 - s)
    let screen = renderer
        .test_blend_colors(
            [0.5, 0.2, 0.0, 1.0],
            [0.5, 0.5, 0.8, 1.0],
            BlendingMode::Screen,
            1.0,
        )
        .expect("screen blend");
    approx(screen, [0.75, 0.6, 0.8, 1.0], 0.01, "Screen");

    // Opaque Overlay: d=0.25 (<=0.5) -> 2*0.25*0.5=0.25; d=0.75 (>0.5) -> 1-2*(0.25)*(0.5)=0.75
    let overlay = renderer
        .test_blend_colors(
            [0.25, 0.75, 0.25, 1.0],
            [0.5, 0.5, 0.8, 1.0],
            BlendingMode::Overlay,
            1.0,
        )
        .expect("overlay blend");
    approx(overlay, [0.25, 0.75, 0.4, 1.0], 0.01, "Overlay");

    // Opaque Diff: |d - s|
    let diff = renderer
        .test_blend_colors(
            [0.8, 0.2, 0.5, 1.0],
            [0.3, 0.6, 0.5, 1.0],
            BlendingMode::Diff,
            1.0,
        )
        .expect("diff blend");
    approx(diff, [0.5, 0.4, 0.0, 1.0], 0.01, "Diff");

    // Color mode preserves destination luminance while adopting source hue/saturation.
    let color_dst = [0.5, 0.5, 0.5, 1.0]; // lum = 0.5
    let color_src = [0.8, 0.1, 0.1, 1.0]; // saturated red
    let color_out = renderer
        .test_blend_colors(color_dst, color_src, BlendingMode::Color, 1.0)
        .expect("color blend");
    let lum_out = 0.2126 * color_out[0] + 0.7152 * color_out[1] + 0.0722 * color_out[2];
    assert!(
        (lum_out - 0.5).abs() <= 0.02,
        "Color mode should preserve dst lum 0.5, got {lum_out:.4}"
    );
    assert!(color_out[0] > color_out[1] && color_out[0] > color_out[2]);

    // Mask modes
    let mask = renderer
        .test_blend_colors(
            [0.8, 0.4, 0.2, 1.0],
            [0.0, 0.0, 0.0, 0.25],
            BlendingMode::Mask,
            1.0,
        )
        .expect("mask blend");
    approx(mask, [0.2, 0.1, 0.05, 0.25], 0.01, "Mask");

    let clip = renderer
        .test_blend_colors(
            [0.0, 0.0, 0.0, 0.5],
            [0.6, 0.2, 0.0, 1.0],
            BlendingMode::ClippingMask,
            1.0,
        )
        .expect("clipping mask blend");
    approx(clip, [0.3, 0.1, 0.0, 0.5], 0.01, "ClippingMask");

    let excl = renderer
        .test_blend_colors(
            [0.8, 0.4, 0.0, 1.0],
            [0.0, 0.0, 0.0, 0.25],
            BlendingMode::Exclude,
            1.0,
        )
        .expect("exclude blend");
    approx(excl, [0.6, 0.3, 0.0, 0.75], 0.01, "Exclude");

    // Full offscreen scene render smoke check.
    let mut scene = Scene::new("GPU Smoke", 640, 360, 3000, 3000);
    scene
        .elements
        .push(SceneElement::new(1, "Square", SceneElementType::Shape));
    let view = renderer
        .render_scene(&scene, 0.0, 160, 90)
        .expect("render scene");
    let _ = view;
}

#[test]
fn all_effect_wgsl_shaders_validate_with_naga() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("effects");
    let mut validated = 0_usize;
    for entry in std::fs::read_dir(&dir).expect("read effects dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) == Some("wgsl") {
            let src = std::fs::read_to_string(&path).expect("read wgsl");
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("effect.wgsl");
            validate_wgsl(name, &src);
            validated += 1;
        }
    }
    assert_eq!(validated, 80, "expected 80 effect WGSL shaders across 9 categories");
}

#[test]
fn lazy_shader_compilation_defers_pipeline_creation_until_used() {
    let Ok(mut renderer) = OffscreenRenderer::new_headless() else {
        return; // Headless CI without GPU adapter.
    };
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("effects");
    let src = std::fs::read_to_string(dir.join("color_exposure.wgsl")).expect("read wgsl");
    let schema = dm_core::EffectSchema {
        id: "color_exposure".to_string(),
        name: "Exposure".to_string(),
        description: "Test exposure".to_string(),
        category: dm_core::EffectCategory::Color,
        tags: vec![],
        effect_type: dm_core::EffectType::Shader,
        params: vec![],
        passes: vec![],
    };

    renderer.register_effect_lazy(schema, src);
    assert_eq!(renderer.registered_effect_count(), 1);
    assert_eq!(renderer.compiled_effect_count(), 0);

    // Render scene without effects -> still 0 compiled pipelines.
    let mut scene = Scene::new("Lazy Test", 128, 128, 3000, 1000);
    scene
        .elements
        .push(SceneElement::new(1, "Quad", SceneElementType::Shape));
    let _ = renderer.render_scene(&scene, 0.0, 64, 64).expect("render no fx");
    assert_eq!(renderer.compiled_effect_count(), 0);

    // Enable color_exposure -> compiled on demand and cached!
    scene.elements[0].effects.push(dm_core::EffectRef {
        instance_id: 1,
        effect_id: "color_exposure".to_string(),
        enabled: true,
        params: Default::default(),
    });
    let _ = renderer.render_scene(&scene, 0.0, 64, 64).expect("render with fx");
    assert_eq!(renderer.compiled_effect_count(), 1);
}

#[test]
fn all_20_live_shapes_and_drawing_produce_finite_valid_meshes() {
    assert_eq!(ALL_LIVE_SHAPES.len(), 20);
    for kind in ALL_LIVE_SHAPES {
        let mesh = tessellate_live_shape(
            &LiveShapeRef {
                kind,
                params: Default::default(),
            },
            180.0,
            180.0,
        )
        .unwrap_or_else(|e| panic!("shape {kind:?} failed: {e}"));
        assert!(!mesh.is_empty(), "shape {kind:?} generated empty mesh");
        assert_eq!(mesh.indices.len() % 3, 0, "shape {kind:?} non-triangle index count");
        for v in &mesh.vertices {
            assert!(
                v.pos[0].is_finite() && v.pos[1].is_finite(),
                "NaN/Inf vertex in {kind:?}"
            );
            assert!(
                v.uv[0].is_finite() && v.uv[1].is_finite(),
                "NaN/Inf uv in {kind:?}"
            );
        }
    }

    let drawing = dm_core::Drawing {
        strokes: vec![
            dm_core::DrawingStroke {
                tool: dm_core::DrawingTool::Pen,
                color: dm_core::Color::WHITE,
                width: 6.0,
                points: vec![
                    dm_core::StrokePoint {
                        position: Vec2::new(-20.0, 0.0),
                        pressure: 1.0,
                        time_ms: 0.0,
                    },
                    dm_core::StrokePoint {
                        position: Vec2::new(20.0, 15.0),
                        pressure: 1.0,
                        time_ms: 100.0,
                    },
                ],
            },
            dm_core::DrawingStroke {
                tool: dm_core::DrawingTool::Eraser,
                color: dm_core::Color::BLACK,
                width: 10.0,
                points: vec![],
            },
        ],
    };
    let dmesh = tessellate_drawing(&drawing).expect("drawing mesh");
    assert!(!dmesh.is_empty());
}

#[test]
fn scale_aware_roundrect_pill_and_font_buckets_work() {
    // Non-uniformly scaled pill: world size = 200*2.4 = 480 x 200*0.35 = 70
    let mut params = std::collections::BTreeMap::new();
    params.insert("radius".to_string(), dm_core::Keyable::constant(35.0));
    let pill = LiveShapeRef {
        kind: LiveShapeKind::RoundRect,
        params,
    };
    let mesh = tessellate_live_shape_scaled(&pill, 200.0, 200.0, 2.4, 0.35).expect("pill mesh");
    assert!(mesh.vertices.len() > 60, "expected smooth high-res corners, got {}", mesh.vertices.len());
    for v in &mesh.vertices {
        assert!(v.pos[0].is_finite() && v.pos[1].is_finite());
    }

    assert_eq!(bucket_font_px(18.0), 24);
    assert_eq!(bucket_font_px(72.0), 96);
    assert_eq!(bucket_font_px(140.0), 160);
    assert_eq!(bucket_font_px(240.0), 256);
    assert_eq!(bucket_font_px(500.0), 384);
    assert_eq!(recommended_atlas_size(48), 512);
    assert_eq!(recommended_atlas_size(128), 1024);
    assert_eq!(recommended_atlas_size(256), 2048);
}

fn write_ppm_rgba(path: &std::path::Path, w: u32, h: u32, rgba: &[u8]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut data = format!("P6\n{w} {h}\n255\n").into_bytes();
    data.reserve((w * h * 3) as usize);
    for px in rgba.chunks_exact(4) {
        data.extend_from_slice(&px[..3]);
    }
    std::fs::write(path, data).expect("write ppm");
}

#[test]
fn gpu_render_quality_roundrect_blur_text_and_eyedropper() {
    let mut renderer = match OffscreenRenderer::new_headless() {
        Ok(r) => r,
        Err(RenderError::NoAdapter) => return,
        Err(e) => panic!("unexpected renderer init error: {e}"),
    };
    let out_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("verify_renders");

    // 1. Thin RoundRect pill with 4x MSAA + scale-aware circular corners
    let mut pill_scene = Scene::new("Pill Verify", 640, 360, 3000, 3000);
    pill_scene.background = dm_core::Color::rgba(0.06, 0.08, 0.11, 1.0);
    let mut pill = SceneElement::new(1, "Pill", SceneElementType::Shape);
    pill.fill_color = dm_core::Keyable::constant(dm_core::Color::rgba(0.06, 0.73, 0.51, 1.0));
    pill.transform.scale = dm_core::Keyable::constant(Vec2::new(2.2, 0.35));
    let mut rp = std::collections::BTreeMap::new();
    rp.insert("radius".to_string(), dm_core::Keyable::constant(40.0));
    pill.live_shape = Some(LiveShapeRef {
        kind: LiveShapeKind::RoundRect,
        params: rp,
    });
    pill_scene.elements.push(pill);
    let _ = renderer.render_scene(&pill_scene, 0.0, 640, 360).expect("render pill");
    let rgba = renderer.readback_present_rgba8().expect("readback pill");
    write_ppm_rgba(&out_dir.join("roundrect_pill.ppm"), 640, 360, &rgba);

    // Verify Eyedropper exact linear->sRGB pick at center of the emerald pill!
    let picked = renderer.sample_pixel_srgb(0.5, 0.5).expect("eyedropper sample");
    assert!(
        (picked.r - 0.06).abs() < 0.03
            && (picked.g - 0.73).abs() < 0.03
            && (picked.b - 0.51).abs() < 0.03,
        "eyedropper expected ~(0.06, 0.73, 0.51), got ({:.3}, {:.3}, {:.3})",
        picked.r,
        picked.g,
        picked.b
    );

    // 2. Circle with strong Dual Kawase Gaussian Blur (radius = 65.0)
    let mut blur_scene = Scene::new("Blur Verify", 640, 360, 3000, 3000);
    blur_scene.background = dm_core::Color::rgba(0.06, 0.08, 0.11, 1.0);
    let mut circ = SceneElement::new(1, "BlurCircle", SceneElementType::Shape);
    circ.fill_color = dm_core::Keyable::constant(dm_core::Color::rgba(0.95, 0.38, 0.25, 1.0));
    circ.live_shape = Some(LiveShapeRef {
        kind: LiveShapeKind::Circle,
        params: Default::default(),
    });
    let mut fx_params = std::collections::BTreeMap::new();
    fx_params.insert(
        "radius".to_string(),
        dm_core::EffectParamValue::Float(dm_core::Keyable::constant(65.0)),
    );
    circ.effects.push(dm_core::EffectRef {
        instance_id: 1,
        effect_id: "blur_gaussian".to_string(),
        enabled: true,
        params: fx_params,
    });
    blur_scene.elements.push(circ);
    let blur_schema = dm_core::EffectSchema {
        id: "blur_gaussian".to_string(),
        name: "Gaussian Blur".to_string(),
        description: "Blur".to_string(),
        category: dm_core::EffectCategory::Blur,
        tags: vec![],
        effect_type: dm_core::EffectType::Shader,
        params: vec![dm_core::EffectParamDef {
            id: "radius".to_string(),
            label: "Radius".to_string(),
            data_type: dm_core::DataType::Float,
            control: dm_core::ParamControl::Slider {
                slider_type: dm_core::SliderType::Float,
                min: 0.0,
                max: 150.0,
                step: 0.5,
            },
            default_value: dm_core::EffectParamValue::Float(dm_core::Keyable::constant(8.0)),
        }],
        passes: vec![],
    };
    let blur_src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("assets")
            .join("effects")
            .join("blur_gaussian.wgsl"),
    )
    .expect("read blur wgsl");
    renderer.register_effect_lazy(blur_schema, blur_src);
    let _ = renderer.render_scene(&blur_scene, 0.0, 640, 360).expect("render blur");
    let rgba_b = renderer.readback_present_rgba8().expect("readback blur");
    write_ppm_rgba(&out_dir.join("circle_blur_65.ppm"), 640, 360, &rgba_b);

    // 3. Large text ("Mosyn Studio" at 130px) with dynamic font atlas bucket
    let font_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("fonts")
        .join("display")
        .join("SpaceGrotesk_wght.ttf");
    if let Ok(bytes) = std::fs::read(&font_path) {
        renderer.register_font_bytes("__default__".to_string(), bytes);
        let mut text_scene = Scene::new("Text Verify", 1280, 360, 3000, 3000);
        text_scene.background = dm_core::Color::rgba(0.06, 0.08, 0.11, 1.0);
        let mut tel = SceneElement::new(1, "Title", SceneElementType::Text);
        tel.fill_color = dm_core::Keyable::constant(dm_core::Color::WHITE);
        if let Some(txt) = tel.text.as_mut() {
            txt.content = "Mosyn Studio".to_string();
            txt.size = dm_core::Keyable::constant(130.0);
            txt.align = dm_core::StyledTextAlign::Center;
            txt.v_align = dm_core::TextVerticalAlign::Middle;
        }
        text_scene.elements.push(tel);
        let _ = renderer.render_scene(&text_scene, 0.0, 1280, 360).expect("render text");
        let rgba_t = renderer.readback_present_rgba8().expect("readback text");
        write_ppm_rgba(&out_dir.join("large_text_130.ppm"), 1280, 360, &rgba_t);
    }
}

#[test]
fn zorder_top_row_is_frontmost_and_copy_background_preserves_layers_behind() {
    let mut renderer = match OffscreenRenderer::new_headless() {
        Ok(r) => r,
        Err(RenderError::NoAdapter) => return,
        Err(e) => panic!("unexpected renderer init error: {e}"),
    };

    // 1. Z-order contract: `elements[0]` (top row in Layers & Timeline) MUST occlude `elements[1]`.
    let mut z_scene = Scene::new("Z-Order Test", 200, 200, 3000, 1000);
    z_scene.background = dm_core::Color::rgba(0.05, 0.05, 0.08, 1.0);
    let mut front_red = SceneElement::new(1, "Top Front (Red)", SceneElementType::Shape);
    front_red.fill_color = dm_core::Keyable::constant(dm_core::Color::rgba(0.95, 0.12, 0.12, 1.0));
    let mut back_green = SceneElement::new(2, "Bottom Back (Green)", SceneElementType::Shape);
    back_green.fill_color = dm_core::Keyable::constant(dm_core::Color::rgba(0.10, 0.90, 0.25, 1.0));
    // Place front_red at index 0, back_green at index 1.
    z_scene.elements.push(front_red);
    z_scene.elements.push(back_green);

    let _ = renderer.render_scene(&z_scene, 0.0, 200, 200).expect("render z-order");
    let center = renderer.sample_pixel_srgb(0.5, 0.5).expect("sample center");
    assert!(
        center.r > 0.8 && center.g < 0.25,
        "elements[0] (red) must appear in FRONT of elements[1] (green), got ({:.3}, {:.3}, {:.3})",
        center.r,
        center.g,
        center.b
    );

    // 2. Copy Background + Blur masked patch must NOT destroy or overwrite layers behind it!
    let fx_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("effects");
    let copy_src = std::fs::read_to_string(fx_dir.join("util_copy_background.wgsl")).expect("copy wgsl");
    let copy_schema = dm_core::EffectSchema {
        id: "util_copy_background".to_string(),
        name: "Copy Background".to_string(),
        description: "Copy".to_string(),
        category: dm_core::EffectCategory::Other,
        tags: vec![],
        effect_type: dm_core::EffectType::Shader,
        params: vec![
            dm_core::EffectParamDef {
                id: "opacity".to_string(),
                label: "Opacity".to_string(),
                data_type: dm_core::DataType::Float,
                control: dm_core::ParamControl::Slider {
                    slider_type: dm_core::SliderType::Percent,
                    min: 0.0,
                    max: 1.0,
                    step: 0.01,
                },
                default_value: dm_core::EffectParamValue::Float(dm_core::Keyable::constant(1.0)),
            },
            dm_core::EffectParamDef {
                id: "tint_amount".to_string(),
                label: "Tint Amount".to_string(),
                data_type: dm_core::DataType::Float,
                control: dm_core::ParamControl::Slider {
                    slider_type: dm_core::SliderType::Percent,
                    min: 0.0,
                    max: 1.0,
                    step: 0.01,
                },
                default_value: dm_core::EffectParamValue::Float(dm_core::Keyable::constant(0.0)),
            },
            dm_core::EffectParamDef {
                id: "tint_color".to_string(),
                label: "Tint Color".to_string(),
                data_type: dm_core::DataType::SolidColor,
                control: dm_core::ParamControl::Color,
                default_value: dm_core::EffectParamValue::Color(dm_core::Keyable::constant(
                    dm_core::Color::rgba(0.08, 0.14, 0.18, 1.0),
                )),
            },
        ],
        passes: vec![dm_core::EffectRenderPassDef {
            name: "util_copy_background_pass".to_string(),
            shader_id: "util_copy_background".to_string(),
            reads_previous: true,
            reads_backdrop: true,
        }],
    };
    let blur_src = std::fs::read_to_string(fx_dir.join("blur_gaussian.wgsl")).expect("blur wgsl");
    let blur_schema = dm_core::EffectSchema {
        id: "blur_gaussian".to_string(),
        name: "Gaussian Blur".to_string(),
        description: "Blur".to_string(),
        category: dm_core::EffectCategory::Blur,
        tags: vec![],
        effect_type: dm_core::EffectType::Shader,
        params: vec![dm_core::EffectParamDef {
            id: "radius".to_string(),
            label: "Radius".to_string(),
            data_type: dm_core::DataType::Float,
            control: dm_core::ParamControl::Slider {
                slider_type: dm_core::SliderType::Float,
                min: 0.0,
                max: 150.0,
                step: 0.5,
            },
            default_value: dm_core::EffectParamValue::Float(dm_core::Keyable::constant(10.0)),
        }],
        passes: vec![],
    };
    renderer.register_effect_lazy(copy_schema, copy_src);
    renderer.register_effect_lazy(blur_schema, blur_src);

    let font_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("fonts")
        .join("display")
        .join("SpaceGrotesk_wght.ttf");
    if let Ok(bytes) = std::fs::read(&font_path) {
        renderer.register_font_bytes("__default__".to_string(), bytes);
    }

    let mut comp = Scene::new("CopyBg Parity", 640, 360, 3000, 1000);
    comp.background = dm_core::Color::rgba(0.06, 0.08, 0.11, 1.0);

    // index 0 (FRONTMOST): small frosted-glass RoundRect with Copy Background + Gaussian Blur covering bottom half
    let mut glass = SceneElement::new(3, "Glass CopyBg", SceneElementType::Shape);
    glass.fill_color = dm_core::Keyable::constant(dm_core::Color::rgba(1.0, 0.9, 0.1, 1.0)); // bright yellow raw fill!
    glass.transform.location = dm_core::Keyable::constant(dm_core::Vec3::new(0.0, 40.0, 0.0));
    glass.transform.scale = dm_core::Keyable::constant(Vec2::new(1.5, 0.45));
    let mut gp = std::collections::BTreeMap::new();
    gp.insert("radius".to_string(), dm_core::Keyable::constant(30.0));
    glass.live_shape = Some(LiveShapeRef {
        kind: LiveShapeKind::RoundRect,
        params: gp,
    });
    glass.effects.push(dm_core::EffectRef {
        instance_id: 1,
        effect_id: "util_copy_background".to_string(),
        enabled: true,
        params: Default::default(),
    });
    let mut bp = std::collections::BTreeMap::new();
    bp.insert(
        "radius".to_string(),
        dm_core::EffectParamValue::Float(dm_core::Keyable::constant(14.0)),
    );
    glass.effects.push(dm_core::EffectRef {
        instance_id: 2,
        effect_id: "blur_gaussian".to_string(),
        enabled: true,
        params: bp,
    });

    // index 1 (MIDDLE): white text "Mosyn Studio"
    let mut title = SceneElement::new(2, "Mosyn Title", SceneElementType::Text);
    title.fill_color = dm_core::Keyable::constant(dm_core::Color::WHITE);
    title.transform.location = dm_core::Keyable::constant(dm_core::Vec3::new(0.0, -48.0, 0.0));
    if let Some(txt) = title.text.as_mut() {
        txt.content = "Mosyn Studio".to_string();
        txt.size = dm_core::Keyable::constant(72.0);
        txt.align = dm_core::StyledTextAlign::Center;
        txt.v_align = dm_core::TextVerticalAlign::Middle;
    }

    // index 2 (BACKMOST): large emerald circle
    let mut circle = SceneElement::new(1, "Green Circle", SceneElementType::Shape);
    circle.fill_color = dm_core::Keyable::constant(dm_core::Color::rgba(0.06, 0.78, 0.45, 1.0));
    circle.transform.scale = dm_core::Keyable::constant(Vec2::new(1.3, 1.3));
    circle.live_shape = Some(LiveShapeRef {
        kind: LiveShapeKind::Circle,
        params: Default::default(),
    });

    comp.elements.push(glass);
    comp.elements.push(title);
    comp.elements.push(circle);

    let _ = renderer.render_scene(&comp, 0.0, 640, 360).expect("render copybg");
    let rgba = renderer.readback_present_rgba8().expect("readback copybg");
    let out_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("verify_renders");
    write_ppm_rgba(&out_dir.join("zorder_copy_bg.ppm"), 640, 360, &rgba);

    // Center of glass pill (y=+40 -> v≈0.61) MUST sample the green circle behind it, NOT raw yellow fill!
    let inside_glass = renderer.sample_pixel_srgb(0.5, 0.61).expect("sample glass");
    assert!(
        inside_glass.g > inside_glass.r && inside_glass.g > 0.35,
        "Copy Background must show blurred green circle, NOT raw yellow! got ({:.3}, {:.3}, {:.3})",
        inside_glass.r,
        inside_glass.g,
        inside_glass.b
    );

    // Outside glass pill, left of text on the green circle (u=0.35, v=0.45) must stay green & untouched!
    let outside_glass = renderer.sample_pixel_srgb(0.35, 0.45).expect("sample outside");
    assert!(
        outside_glass.g > 0.65 && outside_glass.r < 0.2,
        "Layer behind Copy Background must stay untouched outside mask! got ({:.3}, {:.3}, {:.3})",
        outside_glass.r,
        outside_glass.g,
        outside_glass.b
    );

    // Far top-left corner must remain scene background dark slate.
    let corner = renderer.sample_pixel_srgb(0.05, 0.05).expect("sample corner");
    assert!(corner.r < 0.12 && corner.g < 0.15 && corner.b < 0.18);
}

#[test]
fn gpu_group_mask_and_exclude_are_isolated_from_outside_layers() {
    let mut renderer = match OffscreenRenderer::new_headless() {
        Ok(r) => r,
        Err(RenderError::NoAdapter) => return,
        Err(e) => panic!("unexpected renderer init error: {e}"),
    };

    // Sibling background layer (red square covering whole center)
    let build_scene = |mode: dm_core::GroupMode| {
        let mut s = Scene::new("Group Mode", 300, 300, 3000, 2000);
        s.background = dm_core::Color::rgba(0.05, 0.05, 0.08, 1.0);

        let mut mask_shape = SceneElement::new(10, "Mask Circle", SceneElementType::Shape);
        mask_shape.transform.scale = dm_core::Keyable::constant(Vec2::new(0.55, 0.55));
        mask_shape.fill_color = dm_core::Keyable::constant(dm_core::Color::WHITE);
        mask_shape.live_shape = Some(LiveShapeRef {
            kind: LiveShapeKind::Circle,
            params: Default::default(),
        });

        let mut content_shape = SceneElement::new(11, "Blue Box", SceneElementType::Shape);
        content_shape.transform.scale = dm_core::Keyable::constant(Vec2::new(1.0, 1.0));
        content_shape.fill_color = dm_core::Keyable::constant(dm_core::Color::rgba(0.10, 0.45, 0.95, 1.0));

        let mut nested = Scene::new("Nested", 300, 300, 3000, 2000);
        nested.background = dm_core::Color::TRANSPARENT;
        nested.elements = vec![mask_shape, content_shape];

        let mut group_el = SceneElement::new(1, "Group", SceneElementType::Scene);
        group_el.group_mode = mode;
        group_el.nested_scene = Some(Box::new(nested));

        let mut outer_bg = SceneElement::new(2, "Outer Green", SceneElementType::Shape);
        outer_bg.transform.scale = dm_core::Keyable::constant(Vec2::new(1.3, 1.3));
        outer_bg.fill_color = dm_core::Keyable::constant(dm_core::Color::rgba(0.10, 0.85, 0.30, 1.0));

        s.elements = vec![group_el, outer_bg];
        s
    };

    // 1. Mask Group: center is blue (masked content), outer corner of box is GREEN (outer sibling UNTOUCHED!)
    let mask_scene = build_scene(dm_core::GroupMode::Mask);
    let _ = renderer.render_scene(&mask_scene, 0.0, 300, 300).expect("render mask group");
    let m_center = renderer.sample_pixel_srgb(0.5, 0.5).expect("mask center");
    assert!(m_center.b > 0.7 && m_center.g < 0.65, "Mask center must be blue, got {m_center:?}");
    let m_outside_mask = renderer.sample_pixel_srgb(0.24, 0.24).expect("mask outer");
    assert!(m_outside_mask.g > 0.65 && m_outside_mask.b < 0.45, "Mask must not leak to outer green layer, got {m_outside_mask:?}");

    // 2. Exclude Group: center is punched out -> shows outer GREEN layer! Outer corner of box is BLUE!
    let excl_scene = build_scene(dm_core::GroupMode::Exclude);
    let _ = renderer.render_scene(&excl_scene, 0.0, 300, 300).expect("render exclude group");
    let e_center = renderer.sample_pixel_srgb(0.5, 0.5).expect("exclude center");
    assert!(e_center.g > 0.65 && e_center.b < 0.45, "Exclude hole must reveal outer green layer, got {e_center:?}");
    let e_ring = renderer.sample_pixel_srgb(0.24, 0.24).expect("exclude ring");
    assert!(e_ring.b > 0.7 && e_ring.g < 0.65, "Exclude outside hole must stay blue, got {e_ring:?}");
}

#[test]
fn linear_premul_to_srgb_straight_rgba8_preserves_alpha_without_dark_fringe() {
    use dm_core::Color;
    use dm_render::linear_premul_to_srgb_straight_rgba8;

    // 1. Fully transparent pixel zeroes RGB (no garbage / NaN leakage).
    let pixels = vec![
        [0.0, 0.0, 0.0, 0.0],
        [0.5, 0.5, 0.5, 0.0],
        [f32::NAN, f32::INFINITY, -1.0, f32::NAN],
        // 2. Semi-transparent pure white (alpha = 0.5, premultiplied RGB = 0.5 linear)
        //    -> straight sRGB MUST stay pure white (255, 255, 255, 128), NOT darkened gray!
        [0.5, 0.5, 0.5, 0.5],
        // 3. Semi-transparent sRGB coral color round-trips straight without fringe.
        Color::rgba(0.95, 0.35, 0.20, 0.4).to_linear_premultiplied(),
        // 4. Opaque sRGB mid-gray round-trips accurately.
        Color::rgba(0.5, 0.5, 0.5, 1.0).to_linear_premultiplied(),
    ];

    let rgba = linear_premul_to_srgb_straight_rgba8(&pixels);
    assert_eq!(rgba.len(), pixels.len() * 4);

    // Fully transparent / NaN pixels -> [0, 0, 0, 0]
    assert_eq!(&rgba[0..4], &[0, 0, 0, 0]);
    assert_eq!(&rgba[4..8], &[0, 0, 0, 0]);
    assert_eq!(&rgba[8..12], &[0, 0, 0, 0]);

    // Semi-transparent white stays (255, 255, 255, 128)
    assert_eq!(&rgba[12..16], &[255, 255, 255, 128]);

    // Semi-transparent coral unpremultiplies back near (242, 89, 51, 102)
    let c = &rgba[16..20];
    assert!(
        (c[0] as i32 - 242).abs() <= 2
            && (c[1] as i32 - 89).abs() <= 2
            && (c[2] as i32 - 51).abs() <= 2
            && (c[3] as i32 - 102).abs() <= 1,
        "expected coral straight sRGB ~(242, 89, 51, 102), got {c:?}"
    );

    // Opaque mid-gray stays ~(128, 128, 128, 255)
    let g = &rgba[20..24];
    assert!(
        (g[0] as i32 - 128).abs() <= 1 && g[0] == g[1] && g[1] == g[2] && g[3] == 255,
        "expected opaque mid-gray ~(128, 128, 128, 255), got {g:?}"
    );
}

#[test]
fn gpu_transparent_background_frame_readback_is_straight_alpha() {
    let mut renderer = match OffscreenRenderer::new_headless() {
        Ok(r) => r,
        Err(RenderError::NoAdapter) => return,
        Err(e) => panic!("unexpected renderer init error: {e}"),
    };

    // Scene with transparent background and a centered 50%-alpha pure white shape.
    let mut scene = Scene::new("Transparent Frame", 128, 128, 3000, 1000);
    scene.background = dm_core::Color::TRANSPARENT;
    let mut el = SceneElement::new(1, "White Overlay", SceneElementType::Shape);
    el.fill_color = dm_core::Keyable::constant(dm_core::Color::rgba(1.0, 1.0, 1.0, 0.5));
    el.transform.scale = dm_core::Keyable::constant(Vec2::new(0.4, 0.4));
    scene.elements.push(el);

    let _ = renderer
        .render_scene(&scene, 0.0, 128, 128)
        .expect("render transparent scene");
    let rgba = renderer
        .readback_linear_srgb_straight_rgba8()
        .expect("readback straight sRGB");
    assert_eq!(rgba.len(), 128 * 128 * 4);

    // Outer corner must be fully transparent [0, 0, 0, 0].
    assert_eq!(&rgba[0..4], &[0, 0, 0, 0]);

    // Center pixel must remain pure white RGB (~255,255,255) with ~128 alpha (zero dark fringe!).
    let mid_off = (64 * 128 + 64) * 4;
    let px = &rgba[mid_off..mid_off + 4];
    assert!(
        px[0] >= 253 && px[1] >= 253 && px[2] >= 253 && (px[3] as i32 - 128).abs() <= 2,
        "expected straight white semi-transparent pixel ~(255,255,255,128), got {px:?}"
    );
}

#[test]
fn gpu_child_effects_inside_group_apply_correctly() {
    let mut renderer = OffscreenRenderer::new_headless().expect("headless wgpu");
    let eff_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("effects");
    let blur_src = std::fs::read_to_string(eff_dir.join("blur_gaussian.wgsl")).expect("blur wgsl");
    let blur_schema = dm_core::EffectSchema {
        id: "blur_gaussian".to_string(),
        name: "Gaussian Blur".to_string(),
        description: "Blur".to_string(),
        category: dm_core::EffectCategory::Blur,
        tags: vec![],
        effect_type: dm_core::EffectType::Shader,
        params: vec![dm_core::EffectParamDef {
            id: "radius".to_string(),
            label: "Radius".to_string(),
            data_type: dm_core::DataType::Float,
            control: dm_core::ParamControl::Slider {
                slider_type: dm_core::SliderType::Float,
                min: 0.0,
                max: 150.0,
                step: 0.5,
            },
            default_value: dm_core::EffectParamValue::Float(dm_core::Keyable::constant(8.0)),
        }],
        passes: vec![],
    };
    renderer.register_effect_lazy(blur_schema, blur_src);

    let build_scene = |with_blur: bool| {
        let mut root = Scene::new("Grouped Child Effect", 128, 128, 3000, 1000);
        root.background = dm_core::Color::BLACK;

        let mut nested = Scene::new("Nested", 128, 128, 3000, 1000);
        nested.background = dm_core::Color::TRANSPARENT;

        let mut child = SceneElement::new(2, "Inner Square", SceneElementType::Shape);
        child.fill_color = dm_core::Keyable::constant(dm_core::Color::WHITE);
        child.transform.scale = dm_core::Keyable::constant(Vec2::new(0.15, 0.15));
        if with_blur {
            let mut params = std::collections::BTreeMap::new();
            params.insert(
                "radius".to_string(),
                dm_core::EffectParamValue::Float(dm_core::Keyable::constant(22.0)),
            );
            child.effects.push(dm_core::EffectRef {
                instance_id: 1,
                effect_id: "blur_gaussian".to_string(),
                enabled: true,
                params,
            });
        }
        nested.elements.push(child);

        let mut group = SceneElement::new(1, "Group", SceneElementType::Scene);
        group.group_mode = dm_core::GroupMode::Normal;
        group.nested_scene = Some(Box::new(nested));
        root.elements.push(group);
        root
    };

    let _ = renderer
        .render_scene(&build_scene(false), 0.0, 128, 128)
        .expect("render unblurred group");
    let sharp = renderer.readback_present_rgba8().expect("readback sharp");

    let _ = renderer
        .render_scene(&build_scene(true), 0.0, 128, 128)
        .expect("render blurred group");
    let blurred = renderer.readback_present_rgba8().expect("readback blurred");

    // Sample just outside the sharp white square edge (x=88, y=64).
    let off = (64 * 128 + 88) * 4;
    assert!(
        sharp[off] < 10,
        "expected dark pixel outside unblurred child square, got {:?}",
        &sharp[off..off + 4]
    );
    assert!(
        blurred[off] > sharp[off] + 10,
        "expected child blur effect inside group to brighten neighbor pixel: sharp={:?} blurred={:?}",
        &sharp[off..off + 4],
        &blurred[off..off + 4]
    );
}
