struct Globals {
    light_vp: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<storage, read> bones: array<mat4x4<f32>>;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) joints: vec4<u32>,
    @location(5) weights: vec4<f32>,
};

@vertex
fn vs_shadow(in: VsIn) -> @builtin(position) vec4<f32> {
    let w = in.weights;
    let wsum = w.x + w.y + w.z + w.w;
    var wp: vec4<f32>;
    if (wsum > 0.0001) {
        let m = bones[in.joints.x] * w.x
              + bones[in.joints.y] * w.y
              + bones[in.joints.z] * w.z
              + bones[in.joints.w] * w.w;
        wp = m * vec4<f32>(in.pos, 1.0);
    } else {
        wp = vec4<f32>(in.pos, 1.0);
    }
    return globals.light_vp * wp;
}
