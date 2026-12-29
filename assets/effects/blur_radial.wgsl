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
    let center = vec2<f32>(u.p0.y, u.p0.z);
    let d = in.uv - center;
    let max_rad = u.p0.x * 0.0174532925;
    var acc = vec4<f32>(0.0);
    let samples = 12;
    for (var i: i32 = 0; i < samples; i = i + 1) {
        let a = (f32(i) / f32(samples - 1) - 0.5) * max_rad;
        let ca = cos(a);
        let sa = sin(a);
        let rd = vec2<f32>(d.x * ca - d.y * sa, d.x * sa + d.y * ca);
        acc = acc + textureSample(input_tex, samp, clamp(center + rd, vec2<f32>(0.0), vec2<f32>(1.0)));
    }
    return acc / f32(samples);
}
