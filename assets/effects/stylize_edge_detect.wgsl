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

fn ed_luma(uv: vec2<f32>) -> f32 {
    let s = textureSample(input_tex, samp, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)));
    return dot(s.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
}
@fragment
fn fs_effect(in: VsOut) -> @location(0) vec4<f32> {
    let t = 1.0 / max(u.resolution_time.xy, vec2<f32>(1.0));
    let tl = ed_luma(in.uv + vec2<f32>(-t.x, -t.y));
    let tc = ed_luma(in.uv + vec2<f32>(0.0, -t.y));
    let tr = ed_luma(in.uv + vec2<f32>(t.x, -t.y));
    let ml = ed_luma(in.uv + vec2<f32>(-t.x, 0.0));
    let mr = ed_luma(in.uv + vec2<f32>(t.x, 0.0));
    let bl = ed_luma(in.uv + vec2<f32>(-t.x, t.y));
    let bc = ed_luma(in.uv + vec2<f32>(0.0, t.y));
    let br = ed_luma(in.uv + vec2<f32>(t.x, t.y));
    let gx = -tl - 2.0 * ml - bl + tr + 2.0 * mr + br;
    let gy = -tl - 2.0 * tc - tr + bl + 2.0 * bc + br;
    var e = clamp(sqrt(gx * gx + gy * gy) * u.p0.x, 0.0, 1.0);
    if (u.p0.y > 0.5) { e = 1.0 - e; }
    let a = textureSample(input_tex, samp, in.uv).a;
    return vec4<f32>(vec3<f32>(e) * a, a);
}
