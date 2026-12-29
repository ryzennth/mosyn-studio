use dm_script::{eval_expression, ScriptContext, ScriptError};

#[test]
fn evaluates_animation_expressions_and_math_helpers() {
    let ctx = ScriptContext {
        time: 0.5,
        duration: 2.0,
        index: 3.0,
        value: 10.0,
        fps: 30.0,
        ..Default::default()
    };

    assert!((eval_expression("sin(pi * time)", &ctx).unwrap() - 1.0).abs() < 1e-6);
    assert!((eval_expression("lerp(value, 20, time / duration)", &ctx).unwrap() - 12.5).abs() < 1e-6);
    assert_eq!(eval_expression("clamp(index * 5, 0, 12)", &ctx).unwrap(), 12.0);
    assert_eq!(eval_expression("time > 0.25 ? 100 : 0", &ctx).unwrap(), 100.0);
    assert_eq!(eval_expression("10 / 0", &ctx).unwrap(), 0.0);
}

#[test]
fn enforces_step_and_recursion_safety_limits() {
    let strict_steps = ScriptContext {
        max_steps: 4,
        ..Default::default()
    };
    assert!(matches!(
        eval_expression("1 + 2 + 3 + 4 + 5 + 6 + 7", &strict_steps),
        Err(ScriptError::StepLimitExceeded(_))
    ));

    let strict_depth = ScriptContext {
        max_depth: 5,
        ..Default::default()
    };
    assert!(matches!(
        eval_expression("((((((1))))))", &strict_depth),
        Err(ScriptError::RecursionLimitExceeded(_))
    ));
}
