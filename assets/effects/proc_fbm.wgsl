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

fn fbm_hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453123);
}
fn fbm_v(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(fbm_hash(i), fbm_hash(i + vec2<f32>(1.0, 0.0)), s.x),
        mix(fbm_hash(i + vec2<f32>(0.0, 1.0)), fbm_hash(i + vec2<f32>(1.0, 1.0)), s.x),
        s.y
    );
}
@fragment
fn fs_effect(in: VsOut) -> @location(0) vec4<f32> {
    let base = textureSample(input_tex, samp, in.uv);
    var p = in.uv * max(u.p0.x, 0.5) + vec2<f32>(u.resolution_time.z * u.p0.y * 0.4, 0.0);
    var sum = 0.0;
    var amp = 0.5;
    for (var i: i32 = 0; i < 4; i = i + 1) {
        sum = sum + fbm_v(p) * amp;
        p = p * 2.03 + vec2<f32>(1.7, 9.2);
        amp = amp * 0.5;
    }
    let tc = select(u.color0.rgb / max(u.color0.a, 1e-6), vec3<f32>(1.0), u.color0.a <= 1e-5);
    let n_rgb = tc * sum;
    let m = clamp(u.p0.z, 0.0, 1.0) * base.a;
    return vec4<f32>(mix(base.rgb, n_rgb * base.a, m), base.a);
}
