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
    let t = u.resolution_time.z * u.p0.y;
    let dx = (sin(t * 2.3) + 0.5 * sin(t * 5.7 + 1.1)) * u.p0.x * 0.5;
    let dy = (cos(t * 2.9 + 0.7) + 0.5 * sin(t * 6.1 + 2.4)) * u.p0.x * 0.5;
    let ra = (sin(t * 3.1 + 0.3) * 0.7 + 0.3 * cos(t * 7.3)) * u.p0.z * 0.0174532925;
    let d = in.uv - vec2<f32>(0.5) - vec2<f32>(dx, dy);
    let ca = cos(-ra);
    let sa = sin(-ra);
    let uv = vec2<f32>(0.5) + vec2<f32>(d.x * ca - d.y * sa, d.x * sa + d.y * ca);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) { return vec4<f32>(0.0); }
    return textureSample(input_tex, samp, uv);
}
