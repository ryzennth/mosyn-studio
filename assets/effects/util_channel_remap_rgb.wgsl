struct EffectUniforms {
    resolution_time: vec4<f32>,
    p0: vec4<f32>,
    p1: vec4<f32>,
    p2: vec4<f32>,
    p3: vec4<f32>,
    color0: vec4<f32>,
    color1: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: EffectUniforms;
@group(0) @binding(1) var input_tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> VsOut {
    var pos = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    let p = pos[vid];
    return VsOut(vec4<f32>(p, 0.0, 1.0), vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5));
}

fn pick_rgb_src(c: vec4<f32>, idx: f32) -> f32 {
    let i = i32(round(idx));
    if (i == 0) { return c.r; }
    if (i == 1) { return c.g; }
    if (i == 2) { return c.b; }
    if (i == 3) { return c.a; }
    if (i == 4) { return 0.0; }
    if (i == 5) { return 1.0; }
    if (i == 6) { return clamp(1.0 - c.r, 0.0, 1.0); }
    if (i == 7) { return clamp(1.0 - c.g, 0.0, 1.0); }
    if (i == 8) { return clamp(1.0 - c.b, 0.0, 1.0); }
    return clamp(1.0 - c.a, 0.0, 1.0);
}

@fragment
fn fs_effect(in: VsOut) -> @location(0) vec4<f32> {
    let px = textureSample(input_tex, samp, in.uv);
    let a = clamp(px.a, 0.0, 1.0);
    let straight = select(vec3<f32>(0.0), max(px.rgb / max(a, 1e-6), vec3<f32>(0.0)), a > 1e-6);
    let src = vec4<f32>(straight, a);
    let oa = clamp(pick_rgb_src(src, u.p0.w), 0.0, 1.0);
    let orgb = max(
        vec3<f32>(
            pick_rgb_src(src, u.p0.x),
            pick_rgb_src(src, u.p0.y),
            pick_rgb_src(src, u.p0.z),
        ),
        vec3<f32>(0.0),
    );
    return vec4<f32>(orgb * oa, oa);
}
