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
    let n = clamp(i32(round(u.p0.x)), 1, 8);
    let rad = u.p0.z * 0.0174532925;
    let dir = vec2<f32>(cos(rad), sin(rad)) * u.p0.y;
    var out_c = vec4<f32>(0.0);
    for (var i: i32 = n; i >= 0; i = i - 1) {
        let fi = f32(i);
        let uv = in.uv - dir * fi;
        if (uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0) {
            let w = pow(clamp(u.p0.w, 0.05, 0.99), fi);
            let s = textureSample(input_tex, samp, uv) * w;
            out_c = s + out_c * (1.0 - s.a);
        }
    }
    return vec4<f32>(out_c.rgb, clamp(out_c.a, 0.0, 1.0));
}
