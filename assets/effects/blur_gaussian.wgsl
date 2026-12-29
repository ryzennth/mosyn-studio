struct EffectUniforms {
    resolution_time: vec4<f32>,
    p0: vec4<f32>, // x=radius px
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
    // Standalone WGSL fallback (dm-render routes `blur_gaussian` through its multi-pass
    // Dual Kawase pyramid in linear premultiplied `Rgba16Float` with ClampToEdge).
    let radius = max(u.p0.x, 0.0);
    if (radius < 0.05) {
        return textureSample(input_tex, samp, in.uv);
    }
    let texel = vec2<f32>(1.0 / max(u.resolution_time.x, 1.0), 1.0 / max(u.resolution_time.y, 1.0));
    let step_px = clamp(radius / 5.0, 0.5, 1.5);
    let sigma = max(radius * 0.5, 0.5);
    var acc = vec4<f32>(0.0);
    var wsum = 0.0;
    for (var y: i32 = -3; y <= 3; y = y + 1) {
        for (var x: i32 = -3; x <= 3; x = x + 1) {
            let off = vec2<f32>(f32(x), f32(y)) * step_px;
            let d2 = dot(off, off);
            let w = exp(-d2 / (2.0 * sigma * sigma));
            acc = acc + textureSample(input_tex, samp, clamp(in.uv + off * texel, vec2<f32>(0.0), vec2<f32>(1.0))) * w;
            wsum = wsum + w;
        }
    }
    return acc / max(wsum, 1e-6);
}
