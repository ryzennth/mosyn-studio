// Separable Gaussian blur + tinted shadow/glow pass operating strictly in
// LINEAR color space with PREMULTIPLIED alpha (prevents dark halos at soft edges).

struct BlurUniforms {
    direction: vec2<f32>, // (1/w, 0) for horizontal, (0, 1/h) for vertical
    radius: f32,
    tint_strength: f32,   // 0.0 = pure blur, 1.0 = tinted silhouette (shadow/glow)
    tint_color: vec4<f32>, // linear premultiplied RGBA
    offset: vec2<f32>,    // UV offset (used by drop shadow)
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> u: BlurUniforms;
@group(0) @binding(1) var input_tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> VsOut {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0)
    );
    let p = pos[vid];
    var out: VsOut;
    out.clip_pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

@fragment
fn fs_blur(in: VsOut) -> @location(0) vec4<f32> {
    let base_uv = in.uv - u.offset;
    let r = max(u.radius, 0.0);
    if (r < 0.05) {
        let src = textureSample(input_tex, samp, base_uv);
        if (u.tint_strength > 0.0) {
            let tinted = u.tint_color * src.a;
            return mix(src, tinted, clamp(u.tint_strength, 0.0, 1.0));
        }
        return src;
    }
    // Tight 11-tap separable Gaussian (full-res, bilinear step <= 1.25px for zero ghosting)
    let sigma = max(r * 0.5, 0.45);
    let step_px = clamp(r / 5.0, 0.5, 1.25);
    let step_uv = u.direction * step_px;

    var acc = vec4<f32>(0.0);
    var weight_sum = 0.0;
    for (var i: i32 = -5; i <= 5; i = i + 1) {
        let fi = f32(i);
        let d = fi * step_px;
        let w = exp(-(d * d) / (2.0 * sigma * sigma));
        acc = acc + textureSample(input_tex, samp, base_uv + step_uv * fi) * w;
        weight_sum = weight_sum + w;
    }

    let blurred = acc / max(weight_sum, 1e-6);
    if (u.tint_strength > 0.0) {
        let tinted = u.tint_color * blurred.a;
        return mix(blurred, tinted, clamp(u.tint_strength, 0.0, 1.0));
    }
    return blurred;
}
