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
    let d = in.uv - vec2<f32>(0.5);
    let ang = atan2(d.y, d.x) + u.resolution_time.z * u.p0.y;
    let pattern = smoothstep(-0.15, 0.15, sin(ang * max(round(u.p0.x), 2.0)));
    let fade = clamp(1.0 - length(d) * 1.1, 0.0, 1.0);
    let rc = select(u.color0.rgb / max(u.color0.a, 1e-6), vec3<f32>(1.0), u.color0.a <= 1e-5);
    let overlay = rc * pattern * fade * clamp(u.p0.z, 0.0, 1.0) * base.a;
    return vec4<f32>(base.rgb + overlay, base.a);
}
