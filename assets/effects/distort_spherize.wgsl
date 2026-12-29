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

@fragment
fn fs_effect(in: VsOut) -> @location(0) vec4<f32> {
    let d = in.uv - vec2<f32>(0.5);
    let r = max(u.p0.y, 0.05);
    let dist = length(d) / r;
    var uv = in.uv;
    if (dist < 1.0) {
        let p = max(1.0 + u.p0.x * 1.8, 0.25);
        let nd = pow(max(dist, 0.0), select(1.0 / p, p, u.p0.x < 0.0));
        uv = vec2<f32>(0.5) + (d / max(dist, 1e-4)) * nd;
    }
    return textureSample(input_tex, samp, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)));
}
