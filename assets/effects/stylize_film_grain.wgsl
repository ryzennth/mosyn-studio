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

fn fg_hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(12.9898, 78.233))) * 43758.5453123);
}
@fragment
fn fs_effect(in: VsOut) -> @location(0) vec4<f32> {
    let px = textureSample(input_tex, samp, in.uv);
    let a = clamp(px.a, 0.0, 1.0);
    if (a <= 1e-6) { return vec4<f32>(0.0); }
    let t = floor(u.resolution_time.z * 24.0);
    let coord = floor((in.uv * u.resolution_time.xy) / max(u.p0.y, 0.5));
    let n = (fg_hash(coord + vec2<f32>(t * 17.3, t * 31.7)) - 0.5) * 2.0 * u.p0.x;
    let rgb = max(px.rgb / a + vec3<f32>(n), vec3<f32>(0.0));
    return vec4<f32>(rgb * a, a);
}
