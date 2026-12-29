// Output boundary shader: converts LINEAR PREMULTIPLIED working buffer
// into sRGB encoded RGBA output (for viewport presentation or PNG/FFmpeg export).

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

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

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let clamped = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    let low = clamped * 12.92;
    let high = 1.055 * pow(clamped, vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055);
    return select(high, low, clamped <= vec3<f32>(0.0031308));
}

@fragment
fn fs_present(in: VsOut) -> @location(0) vec4<f32> {
    let px = textureSample(src_tex, samp, in.uv);
    let a = clamp(px.a, 0.0, 1.0);
    if (a <= 1e-6) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    // Unpremultiply only for sRGB curve encoding, then re-premultiply output if target is premul.
    let straight = linear_to_srgb(px.rgb / a);
    return vec4<f32>(straight * a, a);
}
