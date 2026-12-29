use std::collections::HashSet;

use dm_core::*;

fn approx_eq(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

#[test]
fn color_linear_premultiplied_roundtrip_and_hex() {
    let c = Color::rgba(0.5, 0.25, 0.8, 0.6);
    let premul = c.to_linear_premultiplied();
    // Premultiplied channels must never exceed alpha for LDR sRGB inputs.
    assert!(premul[0] <= premul[3] + 1e-6);
    assert!(premul[1] <= premul[3] + 1e-6);
    assert!(premul[2] <= premul[3] + 1e-6);
    let back = Color::from_linear_premultiplied(premul);
    assert!(approx_eq(c.r, back.r, 1e-4));
    assert!(approx_eq(c.g, back.g, 1e-4));
    assert!(approx_eq(c.b, back.b, 1e-4));
    assert!(approx_eq(c.a, back.a, 1e-4));

    let parsed = Color::from_hex("#336699CC").expect("valid hex");
    assert_eq!(parsed.to_hex(), "#336699CC");
    assert!(Color::from_hex("#1234").is_err());

    let (h, s, v, a) = c.to_hsv();
    let from_hsv = Color::from_hsv(h, s, v, a);
    assert!(approx_eq(c.r, from_hsv.r, 1e-4));
    assert!(approx_eq(c.g, from_hsv.g, 1e-4));
    assert!(approx_eq(c.b, from_hsv.b, 1e-4));
    assert!(approx_eq(c.a, from_hsv.a, 1e-4));
}

#[test]
fn color_lerp_with_transparent_avoids_dark_fringe() {
    let red = Color::rgba(1.0, 0.0, 0.0, 1.0);
    let clear = Color::TRANSPARENT;
    let mid = red.lerp(&clear, 0.5);
    assert!(approx_eq(mid.a, 0.5, 1e-4));
    // Straight red channel stays pure 1.0 (not darkened to 0.5).
    assert!(approx_eq(mid.r, 1.0, 1e-3));
    assert!(approx_eq(mid.g, 0.0, 1e-3));
}

#[test]
fn all_9_easings_endpoints_and_behavior() {
    let easings = [
        Easing::Linear,
        Easing::EASE_IN_OUT,
        Easing::Step {
            steps: 4,
            hold_start: true,
        },
        Easing::Bounce {
            bounces: 3,
            damping: 0.6,
        },
        Easing::Elastic {
            amplitude: 1.0,
            period: 0.3,
        },
        Easing::ElasticStep {
            amplitude: 1.0,
            period: 0.3,
            steps: 4,
        },
        Easing::Cyclic {
            cycles: 2.0,
            phase: 0.0,
        },
        Easing::Random {
            seed: 42,
            smoothness: 0.5,
        },
        Easing::Reversed {
            inner: Box::new(Easing::EASE_IN),
        },
    ];

    for e in &easings {
        assert!(approx_eq(e.evaluate(0.0), 0.0, 1e-5), "failed t=0 for {e:?}");
        assert!(approx_eq(e.evaluate(1.0), 1.0, 1e-5), "failed t=1 for {e:?}");
        let mid = e.evaluate(0.5);
        assert!(mid.is_finite(), "non-finite midpoint for {e:?}");
    }

    // Reversed(EaseIn)(0.25) == 1 - EaseIn(0.75)
    let rev = Easing::Reversed {
        inner: Box::new(Easing::EASE_IN),
    };
    assert!(approx_eq(
        rev.evaluate(0.25),
        1.0 - Easing::EASE_IN.evaluate(0.75),
        1e-5
    ));

    // Random easing must be deterministic.
    let r = Easing::Random {
        seed: 7,
        smoothness: 0.6,
    };
    assert_eq!(r.evaluate(0.33), r.evaluate(0.33));

    // De Casteljau split preserves Bezier curve shape.
    let (l, r_curve) = Easing::EASE_IN_OUT
        .split_bezier(0.5)
        .expect("should split cubic bezier");
    assert!(l.evaluate(0.5).is_finite());
    assert!(r_curve.evaluate(0.5).is_finite());
    assert!(Easing::Linear.split_bezier(0.5).is_none());
}

#[test]
fn keyable_sort_replace_shift_and_evaluate() {
    let mut k = Keyable::constant(0.0_f32);
    k.set_keyframe(Keyframe::new(100.0, 1000.0), 1.0).unwrap();
    k.set_keyframe(Keyframe::new(0.0, 0.0), 1.0).unwrap();
    // Replace existing keyframe within epsilon
    k.set_keyframe(Keyframe::new(50.0, 1000.4), 1.0).unwrap();
    assert_eq!(k.keyframes.len(), 2);
    assert!(approx_eq(k.evaluate(-50.0), 0.0, 1e-5));
    assert!(approx_eq(k.evaluate(500.2), 25.0, 1e-4));
    assert!(approx_eq(k.evaluate(500.0), 50.0 * (500.0 / 1000.4), 1e-4));
    assert!(approx_eq(k.evaluate(1500.0), 50.0, 1e-5));

    k.shift_all_keyframes(200.0).unwrap();
    assert!(approx_eq(k.keyframes[0].time_ms as f32, 200.0, 1e-4));
    assert!(approx_eq(k.keyframes[1].time_ms as f32, 1200.4, 1e-4));

    k.paste_easing_to_all(Easing::EASE_IN_OUT);
    assert_eq!(k.keyframes[0].easing, Easing::EASE_IN_OUT);

    assert!(k.set_keyframe(Keyframe::new(1.0, f64::NAN), 1.0).is_err());
}

#[test]
fn blending_modes_all_29_unique_and_backing_store() {
    assert_eq!(BlendingMode::ALL.len(), 29);
    let names: HashSet<&str> = BlendingMode::ALL.iter().map(|b| b.display_name()).collect();
    assert_eq!(names.len(), 29);
    assert!(!BlendingMode::Normal.requires_backing_store());
    for mode in BlendingMode::ALL {
        if mode != BlendingMode::Normal {
            assert!(mode.requires_backing_store());
        }
    }
}

#[test]
fn transform_hierarchy_and_parent_cycle_detection() {
    let mut scene = Scene::new("Rig Test", 1920, 1080, 3000, 5000);
    let mut parent = SceneElement::new(1, "Null", SceneElementType::NullObject);
    parent.transform.location = Keyable::constant(Vec3::new(100.0, 50.0, 0.0));
    parent.transform.rotation = Keyable::constant(90.0);

    let mut child = SceneElement::new(2, "Rect", SceneElementType::Shape);
    child.transform.location = Keyable::constant(Vec3::new(20.0, 0.0, 0.0));

    scene.elements.push(parent);
    scene.elements.push(child);
    scene.set_parent(2, Some(1)).unwrap();

    // Self-parenting and cycle must be rejected.
    assert!(matches!(
        scene.set_parent(1, Some(1)),
        Err(CoreError::ParentCycle { .. })
    ));
    assert!(matches!(
        scene.set_parent(1, Some(2)),
        Err(CoreError::ParentCycle { .. })
    ));

    let world = scene.resolve_world_matrix(2, 0.0).unwrap();
    let origin = world.transform_point_2d(Vec2::ZERO);
    // Child local (20,0) rotated +90 deg -> (0,20), plus parent (100,50) -> (100,70).
    assert!(approx_eq(origin.x, 100.0, 1e-3));
    assert!(approx_eq(origin.y, 70.0, 1e-3));
}

#[test]
fn time_mapping_modes_and_speed_map_integration() {
    let mut tm = TimeMapping::default();
    tm.method = ReTimingMethod::Loop;
    assert_eq!(tm.map_time(2500.0, 5000.0, 1000.0, None), Some(500.0));

    tm.method = ReTimingMethod::Blank;
    assert_eq!(tm.map_time(1200.0, 5000.0, 1000.0, None), None);
    assert_eq!(tm.map_time(400.0, 5000.0, 1000.0, None), Some(400.0));

    tm.method = ReTimingMethod::Freeze;
    assert_eq!(tm.map_time(1500.0, 5000.0, 1000.0, None), Some(1000.0));

    tm.method = ReTimingMethod::Stretch;
    assert_eq!(tm.map_time(2500.0, 5000.0, 1000.0, None), Some(500.0));

    // Constant 2x speed map: 400ms local -> 800ms source.
    tm.method = ReTimingMethod::Off;
    let speed = Keyable::constant(2.0_f32);
    assert_eq!(tm.map_time(400.0, 2000.0, 2000.0, Some(&speed)), Some(800.0));

    // Animated linear speed ramp from 1x to 3x over 1000ms -> integral = 2000ms.
    let mut ramp = Keyable::constant(1.0_f32);
    ramp.set_keyframe(Keyframe::new(1.0, 0.0), 1.0).unwrap();
    ramp.set_keyframe(Keyframe::new(3.0, 1000.0), 1.0).unwrap();
    let mapped = tm.map_time(1000.0, 2000.0, 5000.0, Some(&ramp)).unwrap();
    assert!((mapped - 2000.0).abs() < 1.0);
}

#[test]
fn undo_redo_stack_and_dirty_state() {
    let mut scene = Scene::default();
    let mut undo = UndoStack::new(2);
    assert!(!undo.is_dirty());

    undo.execute(
        &mut scene,
        Box::new(AddElementCommand::new(
            SceneElement::new(1, "Layer 1", SceneElementType::Shape),
            None,
        )),
    )
    .unwrap();
    undo.execute(
        &mut scene,
        Box::new(AddElementCommand::new(
            SceneElement::new(2, "Layer 2", SceneElementType::Text),
            None,
        )),
    )
    .unwrap();
    assert_eq!(scene.elements.len(), 2);
    assert!(undo.is_dirty());

    undo.execute(&mut scene, Box::new(ReorderElementCommand::new(0, 1)))
        .unwrap();
    assert_eq!(scene.elements[0].id, 2);

    // Max depth = 2 evicted Add(Layer 1).
    assert!(undo.undo(&mut scene).unwrap());
    assert_eq!(scene.elements[0].id, 1);
    assert!(undo.undo(&mut scene).unwrap());
    assert_eq!(scene.elements.len(), 1);
    assert!(!undo.undo(&mut scene).unwrap());

    assert!(undo.redo(&mut scene).unwrap());
    assert_eq!(scene.elements.len(), 2);

    undo.mark_saved();
    assert!(!undo.is_dirty());

    // Failing command must not pollute undo stack.
    let err = undo.execute(&mut scene, Box::new(SetParentCommand::new(1, Some(1))));
    assert!(err.is_err());
    assert!(!undo.is_dirty());
}

#[test]
fn reorder_command_preserves_parent_references_and_undo_redo() {
    let mut scene = Scene::new("Reorder Parents", 1920, 1080, 3000, 5000);
    let mut parent = SceneElement::new(1, "Rig Null", SceneElementType::NullObject);
    parent.transform.location = Keyable::constant(Vec3::new(100.0, 20.0, 0.0));
    let mut child = SceneElement::new(2, "Child", SceneElementType::Shape);
    child.transform.location = Keyable::constant(Vec3::new(25.0, 0.0, 0.0));
    let other = SceneElement::new(3, "Overlay", SceneElementType::Shape);

    scene.elements.push(parent);
    scene.elements.push(child);
    scene.elements.push(other);
    scene.set_parent(2, Some(1)).unwrap();

    let before_world = scene.resolve_world_matrix(2, 0.0).unwrap();
    let mut undo = UndoStack::new(16);

    // Move child (index 1) after overlay (index 2) — parent stays at index 0.
    undo.execute(&mut scene, Box::new(ReorderElementCommand::new(1, 2)))
        .unwrap();
    assert_eq!(scene.elements[2].id, 2);
    assert_eq!(scene.element(2).unwrap().parent, Some(1));
    assert_eq!(scene.resolve_world_matrix(2, 0.0).unwrap(), before_world);

    // Move parent (index 0) to bottom (index 2) — child still resolves parent world matrix identically.
    undo.execute(&mut scene, Box::new(ReorderElementCommand::new(0, 2)))
        .unwrap();
    assert_eq!(scene.elements[2].id, 1);
    assert_eq!(scene.element(2).unwrap().parent, Some(1));
    assert_eq!(scene.resolve_world_matrix(2, 0.0).unwrap(), before_world);

    // Undo both reorders atomically.
    assert!(undo.undo(&mut scene).unwrap());
    assert_eq!(scene.elements[0].id, 1);
    assert!(undo.undo(&mut scene).unwrap());
    assert_eq!(scene.elements[1].id, 2);
    assert_eq!(scene.element(2).unwrap().parent, Some(1));

    // Redo first reorder.
    assert!(undo.redo(&mut scene).unwrap());
    assert_eq!(scene.elements[2].id, 2);
    assert_eq!(scene.resolve_world_matrix(2, 0.0).unwrap(), before_world);
}

#[test]
fn typography_case_typewriter_and_word_wrap_helpers() {
    use dm_core::{StyledText, TextCaseTransform, TypewriterUnit};

    // Case transforms (Unicode-safe + empty-safe)
    assert_eq!(StyledText::apply_case_transform("", TextCaseTransform::Uppercase), "");
    assert_eq!(
        StyledText::apply_case_transform("hello world-studio", TextCaseTransform::TitleCase),
        "Hello World-Studio"
    );
    assert_eq!(
        StyledText::apply_case_transform("Mosyn Studio é", TextCaseTransform::Uppercase),
        "MOSYN STUDIO É"
    );
    assert_eq!(
        StyledText::apply_case_transform("MOSYN", TextCaseTransform::Lowercase),
        "mosyn"
    );

    // Typewriter range slicing
    assert_eq!(
        StyledText::apply_typewriter("Halo Dunia", TypewriterUnit::Character, 0.0, 0.4),
        "Halo"
    );
    assert_eq!(
        StyledText::apply_typewriter("Satu Dua Tiga Empat", TypewriterUnit::Word, 0.25, 0.75),
        "Dua Tiga"
    );
    assert_eq!(
        StyledText::apply_typewriter("🔥💡🚀", TypewriterUnit::Character, 0.0, 0.66),
        "🔥💡"
    );
    assert_eq!(
        StyledText::apply_typewriter("", TypewriterUnit::Word, 0.0, 1.0),
        ""
    );

    // Word-wrap preserving explicit newlines & breaking oversized single words
    let lines = StyledText::wrap_lines("Alpha beta gamma\nSupercalifragilistic", 20.0, |s| {
        s.chars().count() as f32 * 2.0
    });
    assert!(lines.len() >= 4, "expected wrapped lines, got {lines:?}");
    assert_eq!(lines[0], "Alpha beta");
    assert_eq!(lines[1], "gamma");
    let empty_wrap = StyledText::wrap_lines("", 100.0, |s| s.len() as f32);
    assert_eq!(empty_wrap, vec![""]);
}

#[test]
fn scene_json_roundtrip_all_element_types_and_datatypes() {
    let mut scene = Scene::new("Demo Project", 1080, 1920, 6000, 12_000);
    scene.bookmarks.insert(
        2000,
        SceneBookmark {
            time_ms: 2000,
            label: "Drop".into(),
        },
    );

    let types = [
        SceneElementType::Shape,
        SceneElementType::Drawing,
        SceneElementType::Scene,
        SceneElementType::Text,
        SceneElementType::Audio,
        SceneElementType::Camera,
        SceneElementType::NullObject,
    ];
    for (i, ty) in types.into_iter().enumerate() {
        let mut el = SceneElement::new((i + 1) as u64, format!("{ty:?}"), ty);
        el.blending_mode = BlendingMode::Overlay;
        el.transform
            .opacity
            .set_keyframe(Keyframe::new(0.0, 0.0).with_easing(Easing::EASE_OUT), 1.0)
            .unwrap();
        el.transform
            .opacity
            .set_keyframe(Keyframe::new(1.0, 500.0), 1.0)
            .unwrap();
        scene.elements.push(el);
    }

    let json = serde_json::to_string_pretty(&scene).expect("serialize scene");
    let decoded: Scene = serde_json::from_str(&json).expect("deserialize scene");
    assert_eq!(scene, decoded);
    assert_eq!(decoded.fps(), 60.0);
    assert_eq!(DataType::SolidColor.wgsl_type(), "vec4<f32>");
    assert_eq!(DataType::Quat.wgsl_type(), "mat4x4<f32>");
}

#[test]
fn camera_3d_perspective_dof_and_fog_math() {
    let mut cam = CameraProperties::default();
    cam.focus_blur_enabled = true;
    cam.focus_blur_strength = Keyable::constant(20.0);
    cam.focus_depth_of_field = Keyable::constant(100.0);
    cam.focus_distance = Keyable::constant(1000.0);
    cam.fog_enabled = true;
    cam.fog_near_z = Keyable::constant(500.0);
    cam.fog_far_z = Keyable::constant(1500.0);

    // At focus plane (z=0), DoF blur is 0; far away, it approaches max strength.
    assert!(approx_eq(cam.dof_blur_radius(0.0, 0.0), 0.0, 1e-4));
    assert!(cam.dof_blur_radius(0.0, 400.0) > 10.0);

    // Fog factor ramps smoothly from 0 at near to 1 at far.
    assert!(approx_eq(cam.fog_factor(0.0, 200.0), 0.0, 1e-4));
    assert!(approx_eq(cam.fog_factor(0.0, 1000.0), 0.5, 1e-4));
    assert!(approx_eq(cam.fog_factor(0.0, 2000.0), 1.0, 1e-4));

    let p = Mat4::perspective(60.0, 16.0 / 9.0, 1.0, 5000.0);
    let d = CameraProperties::plane_distance(1080.0, 60.0);
    let mapped = p.transform_point(Vec3::new(0.0, 0.0, -d));
    assert!(mapped.x.abs() < 1e-4 && mapped.y.abs() < 1e-4);
    assert!(mapped.z >= 0.0 && mapped.z <= 1.0);
}

#[test]
fn time_quantization_snaps_scene_time_with_phase() {
    use std::collections::BTreeMap;
    use dm_core::{quantize_layer_time_ms, EffectParamValue, EffectRef};

    let mut el = SceneElement::new(1, "StopMotion", SceneElementType::Shape);
    el.start_time_ms = 0;
    el.end_time_ms = 4000;
    // Without effect -> unchanged
    assert!(approx_eq(quantize_layer_time_ms(&el, 237.0) as f32, 237.0, 1e-4));

    let mut params = BTreeMap::new();
    params.insert("fps".to_string(), EffectParamValue::Float(Keyable::constant(10.0)));
    params.insert("phase_offset_ms".to_string(), EffectParamValue::Float(Keyable::constant(0.0)));
    el.effects.push(EffectRef {
        instance_id: 1,
        effect_id: "util_time_quantization".to_string(),
        enabled: true,
        params,
    });
    // 10 fps => 100ms steps
    assert!(approx_eq(quantize_layer_time_ms(&el, 237.0) as f32, 200.0, 1e-3));
    assert!(approx_eq(quantize_layer_time_ms(&el, 299.0) as f32, 200.0, 1e-3));
    assert!(approx_eq(quantize_layer_time_ms(&el, 305.0) as f32, 300.0, 1e-3));

    // With 25ms phase offset: floor((230+25)/100)*100 - 25 = 175ms
    if let Some(EffectParamValue::Float(k)) = el.effects[0].params.get_mut("phase_offset_ms") {
        k.value = 25.0;
    }
    assert!(approx_eq(quantize_layer_time_ms(&el, 230.0) as f32, 175.0, 1e-3));
}

#[test]
fn echo_keyframe_samples_respects_order_and_decay() {
    use std::collections::BTreeMap;
    use dm_core::{echo_keyframe_samples, EffectParamValue, EffectRef};

    let mut el = SceneElement::new(1, "Echo", SceneElementType::Shape);
    el.start_time_ms = 0;
    el.end_time_ms = 5000;
    let mut params = BTreeMap::new();
    params.insert("count".to_string(), EffectParamValue::Float(Keyable::constant(3.0)));
    params.insert("interval_ms".to_string(), EffectParamValue::Float(Keyable::constant(100.0)));
    params.insert("alpha_start".to_string(), EffectParamValue::Float(Keyable::constant(0.8)));
    params.insert("alpha_decay".to_string(), EffectParamValue::Float(Keyable::constant(0.5)));
    params.insert("order".to_string(), EffectParamValue::Int(0)); // Behind
    el.effects.push(EffectRef {
        instance_id: 1,
        effect_id: "util_echo_keyframes".to_string(),
        enabled: true,
        params,
    });

    let (behind, front) = echo_keyframe_samples(&el, 500.0);
    assert!(front.is_empty());
    assert_eq!(behind.len(), 3);
    // Behind order: oldest -> newest
    assert!(approx_eq(behind[0].0 as f32, 200.0, 1e-3));
    assert!(approx_eq(behind[0].1, 0.2, 1e-3));
    assert!(approx_eq(behind[2].0 as f32, 400.0, 1e-3));
    assert!(approx_eq(behind[2].1, 0.8, 1e-3));

    // Switch to Front order
    el.effects[0].params.insert("order".to_string(), EffectParamValue::Int(1));
    let (behind2, front2) = echo_keyframe_samples(&el, 500.0);
    assert!(behind2.is_empty());
    assert_eq!(front2.len(), 3);
    assert!(approx_eq(front2[0].0 as f32, 400.0, 1e-3));
    assert!(approx_eq(front2[0].1, 0.8, 1e-3));
}

#[test]
fn parenting_helper_weights_position_rotation_and_scale() {
    use std::collections::BTreeMap;
    use dm_core::{EffectParamValue, EffectRef};

    let mut scene = Scene::new("Parent Helper Test", 1920, 1080, 3000, 5000);
    let mut parent = SceneElement::new(1, "Parent", SceneElementType::NullObject);
    parent.transform.location = Keyable::constant(Vec3::new(200.0, 100.0, 0.0));
    parent.transform.rotation = Keyable::constant(90.0);
    parent.transform.scale = Keyable::constant(Vec2::new(2.0, 2.0));

    let mut child = SceneElement::new(2, "Child", SceneElementType::Shape);
    child.transform.location = Keyable::constant(Vec3::ZERO);
    let mut params = BTreeMap::new();
    params.insert("pos_x_pct".to_string(), EffectParamValue::Float(Keyable::constant(50.0)));
    params.insert("pos_y_pct".to_string(), EffectParamValue::Float(Keyable::constant(0.0)));
    params.insert("rot_pct".to_string(), EffectParamValue::Float(Keyable::constant(0.0)));
    params.insert("scale_pct".to_string(), EffectParamValue::Float(Keyable::constant(50.0)));
    child.effects.push(EffectRef {
        instance_id: 1,
        effect_id: "util_parenting_helper".to_string(),
        enabled: true,
        params,
    });

    scene.elements.push(parent);
    scene.elements.push(child);
    scene.set_parent(2, Some(1)).unwrap();

    let m = scene.resolve_world_matrix(2, 0.0).unwrap();
    // Origin transformed: x = 200*0.5 = 100, y = 100*0 = 0
    let o = m.transform_point_2d(Vec2::ZERO);
    assert!(approx_eq(o.x, 100.0, 1e-3));
    assert!(approx_eq(o.y, 0.0, 1e-3));
    // Unit X transformed: rot=0, scale = 1 + (2-1)*0.5 = 1.5
    let ux = m.transform_point_2d(Vec2::new(1.0, 0.0));
    assert!(approx_eq(ux.x - o.x, 1.5, 1e-3));
    assert!(approx_eq(ux.y - o.y, 0.0, 1e-3));
}

#[test]
fn scene_auto_duration_expands_and_shrinks_with_min_floor() {
    let mut scene = Scene::new("Auto Dur", 1920, 1080, 3000, 10_000);
    assert!(scene.auto_duration);

    let mut a = SceneElement::new(1, "Long Clip", SceneElementType::Shape);
    a.start_time_ms = 0;
    a.end_time_ms = 18_500;
    scene.elements.push(a);
    scene.recompute_duration_to_fit_layers();
    assert_eq!(scene.total_time_ms, 18_500);
    assert_eq!(scene.re_timing_out_mark_ms, 18_500);

    // Shortening clip shrinks scene duration when auto_duration is true
    scene.elements[0].end_time_ms = 4200;
    scene.recompute_duration_to_fit_layers();
    assert_eq!(scene.total_time_ms, 4200);

    // Very short / empty scene never collapses below 1000ms
    scene.elements[0].end_time_ms = 200;
    scene.recompute_duration_to_fit_layers();
    assert_eq!(scene.total_time_ms, 1000);

    // With auto_duration disabled, keeps manual duration unless a layer exceeds it
    scene.auto_duration = false;
    scene.total_time_ms = 10_000;
    scene.recompute_duration_to_fit_layers();
    assert_eq!(scene.total_time_ms, 10_000);
    scene.elements[0].end_time_ms = 15_000;
    scene.recompute_duration_to_fit_layers();
    assert_eq!(scene.total_time_ms, 15_000);
}

#[test]
fn clamp_keyframe_local_time_stays_within_layer_bounds() {
    use dm_core::clamp_keyframe_local_time_ms;

    let mut el = SceneElement::new(1, "Clip", SceneElementType::Shape);
    el.start_time_ms = 1000;
    el.end_time_ms = 3500; // local duration = 2500ms

    assert!(approx_eq(clamp_keyframe_local_time_ms(&el, -250.0) as f32, 0.0, 1e-4));
    assert!(approx_eq(clamp_keyframe_local_time_ms(&el, 1200.0) as f32, 1200.0, 1e-4));
    assert!(approx_eq(clamp_keyframe_local_time_ms(&el, 9000.0) as f32, 2500.0, 1e-4));
}

#[test]
fn group_mask_exclude_ungroup_and_batch_undo_redo() {
    use dm_core::{
        BatchAddCommand, BatchRemoveCommand, BatchReplaceCommand, GroupElementsCommand,
        GroupMode, UngroupElementCommand,
    };

    let mut scene = Scene::new("Group Test", 1280, 720, 3000, 8000);
    let mut e1 = SceneElement::new(1, "Top Mask", SceneElementType::Shape);
    e1.start_time_ms = 500;
    e1.end_time_ms = 3500;
    let mut e2 = SceneElement::new(2, "Middle Hero", SceneElementType::Shape);
    e2.start_time_ms = 1000;
    e2.end_time_ms = 4000;
    let mut e3 = SceneElement::new(3, "Bottom Bg", SceneElementType::Shape);
    e3.start_time_ms = 0;
    e3.end_time_ms = 5000;
    scene.elements = vec![e1, e2, e3];

    let mut undo = UndoStack::new(50);

    // 1. Group [1, 2] with Mask mode (should sit at index 0, leaving element 3 at index 1)
    let group_id = scene.next_element_id();
    undo.execute(
        &mut scene,
        Box::new(GroupElementsCommand::new(
            vec![2, 1], // unsorted input -> command must keep Z-order [1, 2]
            group_id,
            GroupMode::Mask,
            "Mask Group 1",
        )),
    )
    .expect("group mask");
    assert_eq!(scene.elements.len(), 2);
    assert_eq!(scene.elements[0].id, group_id);
    assert_eq!(scene.elements[0].group_mode, GroupMode::Mask);
    assert_eq!(scene.elements[0].start_time_ms, 500);
    assert_eq!(scene.elements[0].end_time_ms, 4000);
    let nested = scene.elements[0].nested_scene.as_ref().expect("nested");
    assert_eq!(nested.elements.len(), 2);
    assert_eq!(nested.elements[0].id, 1); // topmost kept at index 0
    assert_eq!(nested.elements[0].start_time_ms, 0);
    assert_eq!(nested.elements[1].id, 2);
    assert_eq!(nested.elements[1].start_time_ms, 500);
    assert_eq!(scene.elements[1].id, 3);

    // Undo Group -> restores exact [1, 2, 3] with original timing
    assert!(undo.undo(&mut scene).unwrap());
    assert_eq!(scene.elements.iter().map(|e| e.id).collect::<Vec<_>>(), vec![1, 2, 3]);
    assert_eq!(scene.elements[0].start_time_ms, 500);
    assert_eq!(scene.elements[1].start_time_ms, 1000);

    // Redo Group
    assert!(undo.redo(&mut scene).unwrap());
    assert_eq!(scene.elements.len(), 2);
    assert_eq!(scene.elements[0].id, group_id);

    // 2. Ungroup back into parent scene
    undo.execute(&mut scene, Box::new(UngroupElementCommand::new(group_id)))
        .expect("ungroup");
    assert_eq!(scene.elements.iter().map(|e| e.id).collect::<Vec<_>>(), vec![1, 2, 3]);
    assert_eq!(scene.elements[0].start_time_ms, 500);
    assert_eq!(scene.elements[1].start_time_ms, 1000);
    assert_eq!(scene.elements[1].end_time_ms, 4000);

    // Undo Ungroup -> group returns
    assert!(undo.undo(&mut scene).unwrap());
    assert_eq!(scene.elements.len(), 2);
    assert_eq!(scene.elements[0].id, group_id);

    // Undo Group -> back to [1, 2, 3]
    assert!(undo.undo(&mut scene).unwrap());
    assert_eq!(scene.elements.len(), 3);

    // 3. Batch duplicate (BatchAddCommand) & undo
    let mut dup1 = scene.elements[0].clone();
    dup1.id = 10;
    let mut dup2 = scene.elements[2].clone();
    dup2.id = 11;
    undo.execute(
        &mut scene,
        Box::new(BatchAddCommand::new("Duplicate Layers", vec![(0, dup1), (1, dup2)])),
    )
    .expect("batch add");
    assert_eq!(scene.elements.len(), 5);
    assert!(undo.undo(&mut scene).unwrap());
    assert_eq!(scene.elements.len(), 3);

    // 4. Batch delete (BatchRemoveCommand) & undo
    undo.execute(
        &mut scene,
        Box::new(BatchRemoveCommand::new("Delete Layers", vec![1, 3])),
    )
    .expect("batch remove");
    assert_eq!(scene.elements.iter().map(|e| e.id).collect::<Vec<_>>(), vec![2]);
    assert!(undo.undo(&mut scene).unwrap());
    assert_eq!(scene.elements.iter().map(|e| e.id).collect::<Vec<_>>(), vec![1, 2, 3]);

    // 5. Batch replace (multi-select drag) & undo
    let b1 = scene.elements[0].clone();
    let mut a1 = b1.clone();
    a1.transform.location.value.x += 50.0;
    let b2 = scene.elements[1].clone();
    let mut a2 = b2.clone();
    a2.transform.location.value.x += 50.0;
    undo.execute(
        &mut scene,
        Box::new(BatchReplaceCommand::new("Move Selection", vec![(b1, a1), (b2, a2)])),
    )
    .expect("batch replace");
    assert!(approx_eq(scene.elements[0].transform.location.value.x, 50.0, 1e-4));
    assert!(approx_eq(scene.elements[1].transform.location.value.x, 50.0, 1e-4));
    assert!(undo.undo(&mut scene).unwrap());
    assert!(approx_eq(scene.elements[0].transform.location.value.x, 0.0, 1e-4));
}
