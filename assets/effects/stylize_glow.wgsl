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
    let texel = (1.0 / max(u.resolution_time.xy, vec2<f32>(1.0))) * max(u.p0.y, 1.0);
    let tint = select(u.color0.rgb / max(u.color0.a, 1e-6), vec3<f32>(1.0), u.color0.a <= 1e-5);
    var acc = vec3<f32>(0.0);
    var acc_a = 0.0;
    let golden = 2.3999632;
    let taps = 16;
    for (var i: i32 = 0; i < taps; i = i + 1) {
        let r = sqrt((f32(i) + 0.5) / f32(taps));
        let a = f32(i) * golden;
        let s = textureSample(input_tex, samp, clamp(in.uv + vec2<f32>(cos(a), sin(a)) * r * texel, vec2<f32>(0.0), vec2<f32>(1.0)));
        let luma = dot(s.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
        let weight = smoothstep(u.p0.x, u.p0.x + 0.25, luma);
        acc = acc + s.rgb * weight;
        acc_a = acc_a + s.a * weight;
    }
    let glow_rgb = (acc / f32(taps)) * tint * max(u.p0.z, 0.0);
    let glow_a = (acc_a / f32(taps)) * min(u.p0.z, 1.0);
    return vec4<f32>(base.rgb + glow_rgb, clamp(base.a + glow_a * (1.0 - base.a), 0.0, 1.0));
}
