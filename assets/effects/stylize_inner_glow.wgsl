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
    let base = textureSample(input_tex, samp, in.uv);
    let a = clamp(base.a, 0.0, 1.0);
    if (a <= 1e-6) { return vec4<f32>(0.0); }
    let texel = (1.0 / max(u.resolution_time.xy, vec2<f32>(1.0))) * max(u.p0.x, 1.0);
    var min_a = 1.0;
    let dirs = 12;
    for (var i: i32 = 0; i < dirs; i = i + 1) {
        let ang = f32(i) * (6.2831853 / f32(dirs));
        let uv = in.uv + vec2<f32>(cos(ang), sin(ang)) * texel;
        let sa = select(0.0, textureSample(input_tex, samp, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0))).a, uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0);
        min_a = min(min_a, sa);
    }
    let rim = clamp((1.0 - min_a) * u.p0.y, 0.0, 1.0);
    let gc = select(u.color0.rgb / max(u.color0.a, 1e-6), vec3<f32>(0.4, 0.65, 1.0), u.color0.a <= 1e-5);
    return vec4<f32>(base.rgb + gc * rim * a, a);
}
