// Base geometry shader operating strictly in LINEAR color space with PREMULTIPLIED alpha.
// Supports:
//   fill_mode = 0 -> solid color
//   fill_mode = 1 -> linear gradient
//   fill_mode = 2 -> radial gradient
//   fill_mode = 3 -> sweep (conic) gradient
//   fill_mode = 4 -> textured media / glyph atlas with crop modes (Stretch/Fit/Fill)

struct Uniforms {
    mvp: mat4x4<f32>,
    solid_color: vec4<f32>,     // linear premultiplied RGBA
    grad_start_end: vec4<f32>,  // (sx, sy, ex, ey) in local UV space
    params: vec4<f32>,          // x=fill_mode, y=crop_mode, z=opacity, w=stop_count
    media_aspect: vec4<f32>,    // x=target_aspect, y=media_aspect, z=is_alpha_mask, w=is_srgb_tex
    stop_offsets: array<vec4<f32>, 2>, // up to 8 stop offsets packed in 2x vec4
    stop_colors: array<vec4<f32>, 8>,  // up to 8 linear premultiplied RGBA stops
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var media_tex: texture_2d<f32>;
@group(0) @binding(2) var media_sampler: sampler;

struct VsIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip_pos = u.mvp * vec4<f32>(in.pos, 0.0, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    return out;
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(high, low, c <= vec3<f32>(0.04045));
}

fn stop_offset_at(idx: i32) -> f32 {
    if (idx < 4) {
        return u.stop_offsets[0][idx];
    }
    return u.stop_offsets[1][idx - 4];
}

fn sample_gradient(raw_t: f32) -> vec4<f32> {
    let count = max(i32(u.params.w), 1);
    let t = clamp(raw_t, 0.0, 1.0);
    if (count == 1 || t <= stop_offset_at(0)) {
        return u.stop_colors[0];
    }
    for (var i: i32 = 0; i < 7; i = i + 1) {
        if (i + 1 >= count) {
            break;
        }
        let o0 = stop_offset_at(i);
        let o1 = stop_offset_at(i + 1);
        if (t <= o1) {
            let span = max(o1 - o0, 1e-5);
            let f = clamp((t - o0) / span, 0.0, 1.0);
            return mix(u.stop_colors[i], u.stop_colors[i + 1], f);
        }
    }
    return u.stop_colors[count - 1];
}

fn apply_crop_uv(uv: vec2<f32>, crop_mode: i32) -> vec2<f32> {
    // crop_mode: 0 = Stretch, 1 = Fit, 2 = Fill
    if (crop_mode == 0) {
        return uv;
    }
    let target_aspect = max(u.media_aspect.x, 1e-5);
    let media_aspect = max(u.media_aspect.y, 1e-5);
    let ratio = target_aspect / media_aspect;
    var c = uv - vec2<f32>(0.5, 0.5);
    if (crop_mode == 1) {
        // Fit: letterbox inside bounds
        if (ratio > 1.0) {
            c.x = c.x * ratio;
        } else {
            c.y = c.y / ratio;
        }
    } else {
        // Fill: cover bounds without distortion
        if (ratio > 1.0) {
            c.y = c.y / ratio;
        } else {
            c.x = c.x * ratio;
        }
    }
    return c + vec2<f32>(0.5, 0.5);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let fill_mode = i32(u.params.x);
    let crop_mode = i32(u.params.y);
    let opacity = clamp(u.params.z, 0.0, 1.0);
    var out_color = u.solid_color;

    if (fill_mode == 1) {
        // Linear gradient
        let a = u.grad_start_end.xy;
        let b = u.grad_start_end.zw;
        let ab = b - a;
        let denom = max(dot(ab, ab), 1e-5);
        let t = dot(in.uv - a, ab) / denom;
        out_color = sample_gradient(t);
    } else if (fill_mode == 2) {
        // Radial gradient
        let a = u.grad_start_end.xy;
        let b = u.grad_start_end.zw;
        let radius = max(length(b - a), 1e-5);
        let t = length(in.uv - a) / radius;
        out_color = sample_gradient(t);
    } else if (fill_mode == 3) {
        // Sweep / conic gradient
        let a = u.grad_start_end.xy;
        let d = in.uv - a;
        let angle = atan2(d.y, d.x);
        let t = fract(angle / 6.2831853 + 1.0);
        out_color = sample_gradient(t);
    } else if (fill_mode == 4) {
        let cuv = apply_crop_uv(in.uv, crop_mode);
        let in_bounds = cuv.x >= 0.0 && cuv.x <= 1.0 && cuv.y >= 0.0 && cuv.y <= 1.0;
        if (!in_bounds) {
            return vec4<f32>(0.0, 0.0, 0.0, 0.0);
        }
        let sampled = textureSample(media_tex, media_sampler, cuv);
        if (u.media_aspect.z > 0.5) {
            // Single-channel glyph / alpha mask tinted by solid linear premultiplied color.
            out_color = u.solid_color * sampled.r;
        } else if (u.media_aspect.w > 0.5) {
            let lin = srgb_to_linear(sampled.rgb);
            out_color = vec4<f32>(lin * sampled.a, sampled.a);
        } else {
            out_color = sampled;
        }
    }

    // Apply vertex color multiplier (defaults to white) and element opacity in premultiplied space.
    return out_color * in.color * opacity;
}
