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

fn rj_hash(n: f32) -> f32 {
    return fract(sin(n * 127.1) * 43758.5453123);
}
@fragment
fn fs_effect(in: VsOut) -> @location(0) vec4<f32> {
    let step_id = floor(u.resolution_time.z * max(u.p0.y, 1.0));
    let ox = (rj_hash(step_id * 1.37) - 0.5) * 2.0 * u.p0.x;
    let oy = (rj_hash(step_id * 2.91 + 7.1) - 0.5) * 2.0 * u.p0.x;
    let uv = in.uv + vec2<f32>(ox, oy);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) { return vec4<f32>(0.0); }
    return textureSample(input_tex, samp, uv);
}
