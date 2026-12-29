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

fn td_hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453123);
}
fn td_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(td_hash(i), td_hash(i + vec2<f32>(1.0, 0.0)), s.x),
        mix(td_hash(i + vec2<f32>(0.0, 1.0)), td_hash(i + vec2<f32>(1.0, 1.0)), s.x),
        s.y
    );
}
@fragment
fn fs_effect(in: VsOut) -> @location(0) vec4<f32> {
    let t = u.resolution_time.z * u.p0.z;
    let p = in.uv * u.p0.y + vec2<f32>(t * 0.4, t * 0.25);
    let nx = td_noise(p) + 0.5 * td_noise(p * 2.1 + vec2<f32>(3.7, 1.9)) - 0.75;
    let ny = td_noise(p + vec2<f32>(5.2, 8.1)) + 0.5 * td_noise(p * 2.1 + vec2<f32>(1.3, 4.7)) - 0.75;
    let uv = clamp(in.uv + vec2<f32>(nx, ny) * u.p0.x, vec2<f32>(0.0), vec2<f32>(1.0));
    return textureSample(input_tex, samp, uv);
}
