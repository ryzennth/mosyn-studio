// Offscreen ping-pong compositor implementing ALL 29 BlendingModes
// strictly in LINEAR color space with PREMULTIPLIED alpha.
//
// Destination (backing store) and source (current layer) are both Rgba16Float
// linear premultiplied textures. Standard W3C premultiplied compositing:
//   Ao = As + Ad - As * Ad
//   Co = (1 - As) * Cd + (1 - Ad) * Cs + As * Ad * B(dc, sc)

struct BlendUniforms {
    mode: u32,
    opacity: f32,
    _pad0: u32,
    _pad1: u32,
};

@group(0) @binding(0) var<uniform> u: BlendUniforms;
@group(0) @binding(1) var dst_tex: texture_2d<f32>;
@group(0) @binding(2) var src_tex: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;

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
    // Flip Y for texture UV space (top-left origin).
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

// --- Non-separable HSL helpers (linear Rec.709 luminance) ---
fn lum(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn clip_color(c_in: vec3<f32>) -> vec3<f32> {
    var c = c_in;
    let l = lum(c);
    let n = min(c.r, min(c.g, c.b));
    let x = max(c.r, max(c.g, c.b));
    if (n < 0.0) {
        c = vec3<f32>(l) + (((c - vec3<f32>(l)) * l) / max(l - n, 1e-5));
    }
    if (x > 1.0) {
        c = vec3<f32>(l) + (((c - vec3<f32>(l)) * (1.0 - l)) / max(x - l, 1e-5));
    }
    return clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn set_lum(c: vec3<f32>, l: f32) -> vec3<f32> {
    let d = l - lum(c);
    return clip_color(c + vec3<f32>(d));
}

fn sat(c: vec3<f32>) -> f32 {
    return max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b));
}

fn set_sat(c_in: vec3<f32>, s: f32) -> vec3<f32> {
    let cmax = max(c_in.r, max(c_in.g, c_in.b));
    let cmin = min(c_in.r, min(c_in.g, c_in.b));
    if (cmax - cmin <= 1e-5) {
        return vec3<f32>(0.0);
    }
    return (c_in - vec3<f32>(cmin)) * (s / (cmax - cmin));
}

// --- Separable channel helpers ---
fn ch_color_burn(d: f32, s: f32) -> f32 {
    if (d >= 1.0) { return 1.0; }
    if (s <= 0.0) { return 0.0; }
    return 1.0 - min(1.0, (1.0 - d) / s);
}

fn ch_color_dodge(d: f32, s: f32) -> f32 {
    if (d <= 0.0) { return 0.0; }
    if (s >= 1.0) { return 1.0; }
    return min(1.0, d / (1.0 - s));
}

fn ch_overlay(d: f32, s: f32) -> f32 {
    return select(1.0 - 2.0 * (1.0 - d) * (1.0 - s), 2.0 * d * s, d <= 0.5);
}

fn ch_soft_light(d: f32, s: f32) -> f32 {
    if (s <= 0.5) {
        return d - (1.0 - 2.0 * s) * d * (1.0 - d);
    }
    let g = select(sqrt(max(d, 0.0)), ((16.0 * d - 12.0) * d + 4.0) * d, d <= 0.25);
    return d + (2.0 * s - 1.0) * (g - d);
}

fn ch_hard_light(d: f32, s: f32) -> f32 {
    return ch_overlay(s, d);
}

fn ch_vivid_light(d: f32, s: f32) -> f32 {
    return select(ch_color_dodge(d, 2.0 * (s - 0.5)), ch_color_burn(d, 2.0 * s), s <= 0.5);
}

fn ch_pin_light(d: f32, s: f32) -> f32 {
    return select(max(d, 2.0 * (s - 0.5)), min(d, 2.0 * s), s <= 0.5);
}

fn blend_rgb(mode: u32, d: vec3<f32>, s: vec3<f32>) -> vec3<f32> {
    let dc = clamp(d, vec3<f32>(0.0), vec3<f32>(1.0));
    let sc = clamp(s, vec3<f32>(0.0), vec3<f32>(1.0));
    switch (mode) {
        // 1: Multiply
        case 1u: { return dc * sc; }
        // 2: Screen
        case 2u: { return dc + sc - dc * sc; }
        // 6: Diff
        case 6u: { return abs(dc - sc); }
        // 7: Exclusion
        case 7u: { return dc + sc - 2.0 * dc * sc; }
        // 8: Lighten
        case 8u: { return max(dc, sc); }
        // 9: Darken
        case 9u: { return min(dc, sc); }
        // 10: LighterColor
        case 10u: { return select(dc, sc, lum(sc) > lum(dc)); }
        // 11: DarkerColor
        case 11u: { return select(dc, sc, lum(sc) < lum(dc)); }
        // 12: ColorBurn
        case 12u: {
            return vec3<f32>(
                ch_color_burn(dc.r, sc.r),
                ch_color_burn(dc.g, sc.g),
                ch_color_burn(dc.b, sc.b)
            );
        }
        // 13: LinearBurn
        case 13u: { return max(dc + sc - vec3<f32>(1.0), vec3<f32>(0.0)); }
        // 14: ColorDodge
        case 14u: {
            return vec3<f32>(
                ch_color_dodge(dc.r, sc.r),
                ch_color_dodge(dc.g, sc.g),
                ch_color_dodge(dc.b, sc.b)
            );
        }
        // 15: LinearDodge (Add)
        case 15u: { return min(dc + sc, vec3<f32>(1.0)); }
        // 16: Overlay
        case 16u: {
            return vec3<f32>(
                ch_overlay(dc.r, sc.r),
                ch_overlay(dc.g, sc.g),
                ch_overlay(dc.b, sc.b)
            );
        }
        // 17: SoftLight
        case 17u: {
            return vec3<f32>(
                ch_soft_light(dc.r, sc.r),
                ch_soft_light(dc.g, sc.g),
                ch_soft_light(dc.b, sc.b)
            );
        }
        // 18: HardLight
        case 18u: {
            return vec3<f32>(
                ch_hard_light(dc.r, sc.r),
                ch_hard_light(dc.g, sc.g),
                ch_hard_light(dc.b, sc.b)
            );
        }
        // 19: SoftOverlay (softer pegtop-style overlay)
        case 19u: {
            let ov = vec3<f32>(
                ch_overlay(dc.r, sc.r),
                ch_overlay(dc.g, sc.g),
                ch_overlay(dc.b, sc.b)
            );
            let sl = vec3<f32>(
                ch_soft_light(dc.r, sc.r),
                ch_soft_light(dc.g, sc.g),
                ch_soft_light(dc.b, sc.b)
            );
            return mix(sl, ov, 0.5);
        }
        // 20: VividLight
        case 20u: {
            return vec3<f32>(
                ch_vivid_light(dc.r, sc.r),
                ch_vivid_light(dc.g, sc.g),
                ch_vivid_light(dc.b, sc.b)
            );
        }
        // 21: LinearLight
        case 21u: { return clamp(dc + 2.0 * sc - vec3<f32>(1.0), vec3<f32>(0.0), vec3<f32>(1.0)); }
        // 22: PinLight
        case 22u: {
            return vec3<f32>(
                ch_pin_light(dc.r, sc.r),
                ch_pin_light(dc.g, sc.g),
                ch_pin_light(dc.b, sc.b)
            );
        }
        // 23: Hue
        case 23u: { return set_lum(set_sat(sc, sat(dc)), lum(dc)); }
        // 24: Saturation
        case 24u: { return set_lum(set_sat(dc, sat(sc)), lum(dc)); }
        // 25: Color
        case 25u: { return set_lum(sc, lum(dc)); }
        // 26: Luminance
        case 26u: { return set_lum(dc, lum(sc)); }
        // 27: Subtract
        case 27u: { return max(dc - sc, vec3<f32>(0.0)); }
        // 28: Divide
        case 28u: { return min(dc / max(sc, vec3<f32>(1e-5)), vec3<f32>(1.0)); }
        // 0: Normal (fallback)
        default: { return sc; }
    }
}

@fragment
fn fs_blend(in: VsOut) -> @location(0) vec4<f32> {
    let dst = textureSample(dst_tex, samp, in.uv);
    let src = textureSample(src_tex, samp, in.uv) * clamp(u.opacity, 0.0, 1.0);

    // Mask modes operate directly on premultiplied alpha.
    if (u.mode == 3u) {
        // Mask: keep destination inside source silhouette.
        return dst * src.a;
    }
    if (u.mode == 4u) {
        // ClippingMask: keep source clipped inside destination silhouette.
        return src * dst.a;
    }
    if (u.mode == 5u) {
        // Exclude: cut source silhouette out of destination.
        return dst * (1.0 - src.a);
    }

    // Fast path for Normal (Porter-Duff Source Over).
    if (u.mode == 0u) {
        return src + dst * (1.0 - src.a);
    }

    let sa = clamp(src.a, 0.0, 1.0);
    let da = clamp(dst.a, 0.0, 1.0);
    let sc = select(vec3<f32>(0.0), src.rgb / max(sa, 1e-6), sa > 1e-6);
    let dc = select(vec3<f32>(0.0), dst.rgb / max(da, 1e-6), da > 1e-6);

    let blended = blend_rgb(u.mode, dc, sc);
    let out_rgb = (1.0 - sa) * dst.rgb + (1.0 - da) * src.rgb + sa * da * blended;
    let out_a = sa + da - sa * da;
    return vec4<f32>(out_rgb, out_a);
}
