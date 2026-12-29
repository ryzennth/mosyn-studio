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

fn sf_hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453123);
}
@fragment
fn fs_effect(in: VsOut) -> @location(0) vec4<f32> {
    let base = textureSample(input_tex, samp, in.uv);
    let cell = floor(in.uv * max(u.p0.x, 4.0));
    let f = fract(in.uv * max(u.p0.x, 4.0)) - vec2<f32>(0.5);
    let rnd = sf_hash(cell);
    var star = 0.0;
    if (rnd > 0.88) {
        let tw = 0.5 + 0.5 * sin(u.resolution_time.z * u.p0.y + rnd * 50.0);
        let d = length(f);
        star = smoothstep(0.18, 0.02, d) * tw * max(u.p0.z, 0.0);
    }
    return vec4<f32>(base.rgb + vec3<f32>(star) * base.a, base.a);
}
