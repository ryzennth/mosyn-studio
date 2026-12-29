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
    let t = (1.0 / max(u.resolution_time.xy, vec2<f32>(1.0))) * max(u.p0.y, 0.5);
    let c = textureSample(input_tex, samp, in.uv);
    let n = textureSample(input_tex, samp, clamp(in.uv + vec2<f32>(0.0, -t.y), vec2<f32>(0.0), vec2<f32>(1.0)));
    let s = textureSample(input_tex, samp, clamp(in.uv + vec2<f32>(0.0, t.y), vec2<f32>(0.0), vec2<f32>(1.0)));
    let e = textureSample(input_tex, samp, clamp(in.uv + vec2<f32>(t.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)));
    let w = textureSample(input_tex, samp, clamp(in.uv + vec2<f32>(-t.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)));
    let lap = c * 4.0 - (n + s + e + w);
    let out_c = c + lap * u.p0.x;
    return vec4<f32>(max(out_c.rgb, vec3<f32>(0.0)), clamp(c.a, 0.0, 1.0));
}
