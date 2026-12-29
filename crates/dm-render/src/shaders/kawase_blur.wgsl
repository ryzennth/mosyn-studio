// Dual Kawase multi-pass downsample/upsample blur operating strictly in
// LINEAR color space with PREMULTIPLIED alpha (`Rgba16Float`, `ClampToEdge`).
// Produces smooth, ghost-free gradients even at very large radii (40-150+ px).

struct KawaseUniforms {
    texel_size: vec2<f32>, // 1.0 / src_size
    offset: f32,           // fractional sample offset (0.5..=2.2)
    tint_strength: f32,    // 0.0 = pure blur, 1.0 = tinted silhouette (shadow/glow/fog)
    tint_color: vec4<f32>, // linear premultiplied RGBA
    uv_offset: vec2<f32>,  // UV shift (drop shadow)
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> u: KawaseUniforms;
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
    return VsOut(
        vec4<f32>(p, 0.0, 1.0),
        vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5)
    );
}

@fragment
fn fs_downsample(in: VsOut) -> @location(0) vec4<f32> {
    let half_px = u.texel_size * (0.5 * u.offset);
    var sum = textureSample(input_tex, samp, in.uv) * 4.0;
    sum = sum + textureSample(input_tex, samp, in.uv + vec2<f32>(-half_px.x, -half_px.y));
    sum = sum + textureSample(input_tex, samp, in.uv + vec2<f32>( half_px.x, -half_px.y));
    sum = sum + textureSample(input_tex, samp, in.uv + vec2<f32>(-half_px.x,  half_px.y));
    sum = sum + textureSample(input_tex, samp, in.uv + vec2<f32>( half_px.x,  half_px.y));
    return sum * 0.125;
}

@fragment
fn fs_upsample(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.uv - u.uv_offset;
    let half_px = u.texel_size * (0.5 * u.offset);
    var sum = textureSample(input_tex, samp, uv + vec2<f32>(-half_px.x * 2.0, 0.0));
    sum = sum + textureSample(input_tex, samp, uv + vec2<f32>(-half_px.x,  half_px.y)) * 2.0;
    sum = sum + textureSample(input_tex, samp, uv + vec2<f32>( 0.0,  half_px.y * 2.0));
    sum = sum + textureSample(input_tex, samp, uv + vec2<f32>( half_px.x,  half_px.y)) * 2.0;
    sum = sum + textureSample(input_tex, samp, uv + vec2<f32>( half_px.x * 2.0, 0.0));
    sum = sum + textureSample(input_tex, samp, uv + vec2<f32>( half_px.x, -half_px.y)) * 2.0;
    sum = sum + textureSample(input_tex, samp, uv + vec2<f32>( 0.0, -half_px.y * 2.0));
    sum = sum + textureSample(input_tex, samp, uv + vec2<f32>(-half_px.x, -half_px.y)) * 2.0;
    let blurred = sum / 12.0;
    if (u.tint_strength > 0.0) {
        let tinted = u.tint_color * blurred.a;
        return mix(blurred, tinted, clamp(u.tint_strength, 0.0, 1.0));
    }
    return blurred;
}
