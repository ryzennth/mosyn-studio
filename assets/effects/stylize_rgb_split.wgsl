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
    let rad = u.p0.y * 0.0174532925;
    let d = vec2<f32>(cos(rad), sin(rad)) * u.p0.x;
    let r = textureSample(input_tex, samp, clamp(in.uv + d, vec2<f32>(0.0), vec2<f32>(1.0)));
    let g = textureSample(input_tex, samp, in.uv);
    let b = textureSample(input_tex, samp, clamp(in.uv - d, vec2<f32>(0.0), vec2<f32>(1.0)));
    let a = clamp(max(max(r.a, g.a), b.a), 0.0, 1.0);
    return vec4<f32>(r.r, g.g, b.b, a);
}
