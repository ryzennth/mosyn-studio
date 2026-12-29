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
    let fg = textureSample(input_tex, samp, in.uv);
    let scale = max(u.p0.x, 1.0);
    let radius = clamp(u.p0.y, 0.0, 24.0);
    let dim = clamp(u.p0.z, 0.0, 1.0);
    let bg_opacity = clamp(u.p0.w, 0.0, 1.0);

    let bg_uv = (in.uv - vec2<f32>(0.5)) / scale + vec2<f32>(0.5);
    let texel = vec2<f32>(1.0 / max(u.resolution_time.x, 1.0), 1.0 / max(u.resolution_time.y, 1.0));
    let off = texel * radius;

    var acc = vec4<f32>(0.0);
    acc += textureSample(input_tex, samp, clamp(bg_uv, vec2<f32>(0.0), vec2<f32>(1.0))) * 0.25;
    acc += textureSample(input_tex, samp, clamp(bg_uv + vec2<f32>(off.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0))) * 0.125;
    acc += textureSample(input_tex, samp, clamp(bg_uv + vec2<f32>(-off.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0))) * 0.125;
    acc += textureSample(input_tex, samp, clamp(bg_uv + vec2<f32>(0.0, off.y), vec2<f32>(0.0), vec2<f32>(1.0))) * 0.125;
    acc += textureSample(input_tex, samp, clamp(bg_uv + vec2<f32>(0.0, -off.y), vec2<f32>(0.0), vec2<f32>(1.0))) * 0.125;
    acc += textureSample(input_tex, samp, clamp(bg_uv + vec2<f32>(off.x, off.y) * 0.7, vec2<f32>(0.0), vec2<f32>(1.0))) * 0.0625;
    acc += textureSample(input_tex, samp, clamp(bg_uv + vec2<f32>(-off.x, off.y) * 0.7, vec2<f32>(0.0), vec2<f32>(1.0))) * 0.0625;
    acc += textureSample(input_tex, samp, clamp(bg_uv + vec2<f32>(off.x, -off.y) * 0.7, vec2<f32>(0.0), vec2<f32>(1.0))) * 0.0625;
    acc += textureSample(input_tex, samp, clamp(bg_uv + vec2<f32>(-off.x, -off.y) * 0.7, vec2<f32>(0.0), vec2<f32>(1.0))) * 0.0625;

    let bg = vec4<f32>(acc.rgb * (1.0 - dim) * bg_opacity, acc.a * bg_opacity);
    return fg + bg * (1.0 - clamp(fg.a, 0.0, 1.0));
}
