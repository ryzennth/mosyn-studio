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
    let rad = u.p0.y * 0.0174532925;
    let dir = vec2<f32>(cos(rad), sin(rad));
    let sc = select(u.color0.rgb / max(u.color0.a, 1e-6), vec3<f32>(0.0), u.color0.a <= 1e-5);
    var sh_a = 0.0;
    let steps = 16;
    for (var i: i32 = 1; i <= steps; i = i + 1) {
        let f = f32(i) / f32(steps);
        let uv = in.uv - dir * u.p0.x * f;
        if (uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0) {
            let s = textureSample(input_tex, samp, uv).a * (1.0 - f * 0.55);
            sh_a = max(sh_a, s);
        }
    }
    let final_sh_a = clamp(sh_a * u.p0.z, 0.0, 1.0);
    let out_a = base.a + final_sh_a * (1.0 - base.a);
    let out_rgb = base.rgb + sc * final_sh_a * (1.0 - base.a);
    return vec4<f32>(out_rgb, clamp(out_a, 0.0, 1.0));
}
