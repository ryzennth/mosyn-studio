struct EffectUniforms {
    resolution_time: vec4<f32>,
    p0: vec4<f32>, // x=pinch, y=swirl deg, z=radius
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
    let center = vec2<f32>(0.5, 0.5);
    var d = in.uv - center;
    let r = length(d);
    let max_r = max(u.p0.z, 0.05);
    if (r < max_r) {
        let pct = 1.0 - r / max_r;
        let swirl = pct * pct * u.p0.y * 0.017453292;
        let s = sin(swirl);
        let c = cos(swirl);
        d = vec2<f32>(d.x * c - d.y * s, d.x * s + d.y * c);
        let scale = 1.0 - u.p0.x * pct * pct * 0.65;
        d = d * max(scale, 0.1);
    }
    return textureSample(input_tex, samp, clamp(center + d, vec2<f32>(0.0), vec2<f32>(1.0)));
}
