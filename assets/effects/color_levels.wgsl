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
    let span = max(u.p0.y - u.p0.x, 0.005);
    var v = clamp((straight - vec3<f32>(u.p0.x)) / span, vec3<f32>(0.0), vec3<f32>(1.0));
    v = pow(v, vec3<f32>(1.0 / max(u.p0.z, 0.05)));
    v = mix(vec3<f32>(u.p0.w), vec3<f32>(u.p1.x), v);
    return vec4<f32>(max(v, vec3<f32>(0.0)) * a, a);
}
