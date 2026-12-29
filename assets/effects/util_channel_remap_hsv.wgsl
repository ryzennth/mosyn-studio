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

fn rgb_to_hsv(c: vec3<f32>) -> vec3<f32> {
    let cmax = max(c.r, max(c.g, c.b));
    let cmin = min(c.r, min(c.g, c.b));
    let d = cmax - cmin;
    var h = 0.0;
    if (d > 1e-6) {
        if (cmax == c.r) {
            h = ((c.g - c.b) / d) % 6.0;
        } else if (cmax == c.g) {
            h = ((c.b - c.r) / d) + 2.0;
        } else {
            h = ((c.r - c.g) / d) + 4.0;
        }
        h = fract(h / 6.0);
    }
    let s = select(0.0, d / max(cmax, 1e-6), cmax > 1e-6);
    return vec3<f32>(h, s, cmax);
}

fn hsv_to_rgb(hsv: vec3<f32>) -> vec3<f32> {
    let h = fract(hsv.x) * 6.0;
    let s = clamp(hsv.y, 0.0, 1.0);
    let v = max(hsv.z, 0.0);
    let f = h - floor(h);
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let sector = i32(floor(h)) % 6;
    if (sector == 0) { return vec3<f32>(v, t, p); }
    if (sector == 1) { return vec3<f32>(q, v, p); }
    if (sector == 2) { return vec3<f32>(p, v, t); }
    if (sector == 3) { return vec3<f32>(p, q, v); }
    if (sector == 4) { return vec3<f32>(t, p, v); }
    return vec3<f32>(v, p, q);
}

fn pick_hsva(src: vec4<f32>, idx: f32) -> f32 {
    let i = i32(round(idx));
    if (i == 0) { return src.x; }
    if (i == 1) { return src.y; }
    if (i == 2) { return src.z; }
    if (i == 3) { return src.w; }
    if (i == 4) { return 0.0; }
    return 1.0;
}

@fragment
fn fs_effect(in: VsOut) -> @location(0) vec4<f32> {
    let px = textureSample(input_tex, samp, in.uv);
    let a = clamp(px.a, 0.0, 1.0);
    let straight = select(vec3<f32>(0.0), max(px.rgb / max(a, 1e-6), vec3<f32>(0.0)), a > 1e-6);
    let hsv = rgb_to_hsv(straight);
    let src = vec4<f32>(hsv, a);
    let out_hsv = vec3<f32>(
        pick_hsva(src, u.p0.x),
        pick_hsva(src, u.p0.y),
        pick_hsva(src, u.p0.z),
    );
    let oa = clamp(pick_hsva(src, u.p0.w), 0.0, 1.0);
    let rgb = max(hsv_to_rgb(out_hsv), vec3<f32>(0.0));
    return vec4<f32>(rgb * oa, oa);
}
