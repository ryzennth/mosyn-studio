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
    let rgb = max(px.rgb / a, vec3<f32>(0.0));
    let luma = clamp(dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0, 1.0);
    let w_sh = pow(1.0 - luma, 2.0);
    let w_hi = pow(luma, 2.0);
    let w_md = max(1.0 - w_sh - w_hi, 0.0);
    let shift = vec3<f32>(u.p0.x, 0.0, u.p0.y) * w_sh
              + vec3<f32>(u.p0.z, u.p0.w, u.p1.x) * w_md
              + vec3<f32>(u.p1.y, 0.0, u.p1.z) * w_hi;
    let out_rgb = max(rgb + shift, vec3<f32>(0.0));
    return vec4<f32>(out_rgb * a, a);
}
