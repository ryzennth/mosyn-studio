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
@group(0) @binding(3) var backdrop_tex: texture_2d<f32>;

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
    let fg = textureSample(input_tex, samp, in.uv);
    let bg = textureSample(backdrop_tex, samp, in.uv);
    let opacity = clamp(u.p0.x, 0.0, 1.0);
    let tint_amt = clamp(u.p0.y, 0.0, 1.0);
    let mask_a = clamp(fg.a * opacity, 0.0, 1.0);
    let bg_rgb = select(vec3<f32>(0.0), max(bg.rgb / max(bg.a, 1e-6), vec3<f32>(0.0)), bg.a > 1e-6);
    let tinted = mix(bg_rgb, u.color0.rgb, tint_amt);
    return vec4<f32>(tinted * mask_a, mask_a);
}
