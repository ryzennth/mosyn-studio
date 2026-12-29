struct EffectUniforms {
    resolution_time: vec4<f32>,
    p0: vec4<f32>, // x=strength px, y=angle deg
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
    let rad = u.p0.y * 0.017453292;
    let dir = vec2<f32>(cos(rad), sin(rad));
    let texel = vec2<f32>(1.0 / max(u.resolution_time.x, 1.0), 1.0 / max(u.resolution_time.y, 1.0));
    let span = dir * u.p0.x * texel;
    var acc = vec4<f32>(0.0);
    for (var i: i32 = -4; i <= 4; i = i + 1) {
        acc = acc + textureSample(input_tex, samp, in.uv + span * (f32(i) / 4.0));
    }
    return acc / 9.0;
}
