struct BloomParams {
    texel_size: vec2<f32>,
    threshold: f32,
    dir_x: f32,
    dir_y: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_samp: sampler;
@group(0) @binding(2) var<uniform> params: BloomParams;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) idx: u32) -> VsOut {
    var p = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>( 3.0,  1.0),
        vec2<f32>(-1.0,  1.0),
    );
    var out: VsOut;
    let xy = p[idx];
    out.pos = vec4<f32>(xy, 0.0, 1.0);
    out.uv = vec2<f32>(xy.x * 0.5 + 0.5, 0.5 - xy.y * 0.5);
    return out;
}

@fragment
fn fs_extract(in: VsOut) -> @location(0) vec4<f32> {
    let c = textureSample(src_tex, src_samp, in.uv);
    // Foreground only: prevents transparent or green-screen pixels from ever bleeding bloom!
    if (c.a < 0.05) {
        return vec4<f32>(0.0);
    }
    let lum = dot(c.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let knee = 0.5;
    let soft = clamp((lum - params.threshold + knee) / (2.0 * knee), 0.0, 1.0);
    let contrib = max(soft * soft * knee, lum - params.threshold) / max(lum, 1e-4);
    let bright = min(c.rgb * max(contrib, 0.0) * c.a, vec3<f32>(6.0));
    return vec4<f32>(bright, 1.0);
}

@fragment
fn fs_blur(in: VsOut) -> @location(0) vec4<f32> {
    let step = vec2<f32>(params.dir_x, params.dir_y) * params.texel_size;
    var acc = textureSample(src_tex, src_samp, in.uv).rgb * 0.227027;
    acc = acc + textureSample(src_tex, src_samp, in.uv + step * 1.384615).rgb * 0.316216;
    acc = acc + textureSample(src_tex, src_samp, in.uv - step * 1.384615).rgb * 0.316216;
    acc = acc + textureSample(src_tex, src_samp, in.uv + step * 3.230769).rgb * 0.070270;
    acc = acc + textureSample(src_tex, src_samp, in.uv - step * 3.230769).rgb * 0.070270;
    return vec4<f32>(acc, 1.0);
}
