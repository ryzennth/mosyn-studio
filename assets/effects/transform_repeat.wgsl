struct EffectUniforms {
    resolution_time: vec4<f32>,
    p0: vec4<f32>, // x=copies, y=ox, z=oy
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
    let copies = clamp(i32(round(u.p0.x)), 1, 6);
    let step_uv = vec2<f32>(u.p0.y, u.p0.z);
    var acc = vec4<f32>(0.0);
    for (var i: i32 = 0; i < 6; i = i + 1) {
        if (i >= copies) { break; }
        let uv = in.uv - step_uv * f32(i);
        if (uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0) {
            let fade = 1.0 - f32(i) / max(f32(copies), 1.0) * 0.65;
            let s = textureSample(input_tex, samp, uv) * fade;
            // Porter-Duff over
            acc = acc + s * (1.0 - acc.a);
        }
    }
    return acc;
}
