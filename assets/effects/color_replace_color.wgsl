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
    let px = textureSample(input_tex, samp, in.uv);
    let a = clamp(px.a, 0.0, 1.0);
    if (a <= 1e-6) { return vec4<f32>(0.0); }
    let straight = max(px.rgb / a, vec3<f32>(0.0));
    let src_c = select(u.color0.rgb / max(u.color0.a, 1e-6), vec3<f32>(1.0, 0.0, 0.0), u.color0.a <= 1e-5);
    let dst_c = select(u.color1.rgb / max(u.color1.a, 1e-6), vec3<f32>(0.0, 0.5, 1.0), u.color1.a <= 1e-5);
    let dist = length(straight - src_c);
    let m = 1.0 - smoothstep(u.p0.x, u.p0.x + max(u.p0.y, 0.005), dist);
    let luma = dot(straight, vec3<f32>(0.2126, 0.7152, 0.0722));
    let replaced = dst_c * max(luma * 1.6, 0.08);
    let out_rgb = mix(straight, replaced, m);
    return vec4<f32>(out_rgb * a, a);
}
