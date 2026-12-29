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
    let texel = 1.0 / max(u.resolution_time.xy, vec2<f32>(1.0));
    let rad = max(u.p0.x, 0.0);
    let boost = max(u.p0.y, 0.0);
    var acc_rgb = vec3<f32>(0.0);
    var acc_a = 0.0;
    var w_sum = 0.0;
    let golden = 2.3999632;
    let taps = 20;
    for (var i: i32 = 0; i < taps; i = i + 1) {
        let f = (f32(i) + 0.5) / f32(taps);
        let r = sqrt(f) * rad;
        let a = f32(i) * golden;
        let uv = clamp(in.uv + vec2<f32>(cos(a), sin(a)) * r * texel, vec2<f32>(0.0), vec2<f32>(1.0));
        let s = textureSample(input_tex, samp, uv);
        let luma = dot(s.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
        let w = 1.0 + luma * boost * 3.0;
        acc_rgb = acc_rgb + s.rgb * w;
        acc_a = acc_a + s.a * w;
        w_sum = w_sum + w;
    }
    let inv = 1.0 / max(w_sum, 1e-5);
    return vec4<f32>(acc_rgb * inv, clamp(acc_a * inv, 0.0, 1.0));
}
