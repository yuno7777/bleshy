// Inverted-hull back-face extrusion shader for crisp stylised toon outlines (Section 38).

struct OutlineScene {
    view_proj: mat4x4<f32>,
};

struct OutlineParams {
    color: vec4<f32>,
    width_pad: vec4<f32>, // x = outline width in meters
};

@group(0) @binding(0) var<uniform> scene: OutlineScene;
@group(1) @binding(0) var<uniform> params: OutlineParams;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(5) model_0: vec4<f32>,
    @location(6) model_1: vec4<f32>,
    @location(7) model_2: vec4<f32>,
    @location(8) model_3: vec4<f32>,
    @location(9) norm_0: vec3<f32>,
    @location(10) norm_1: vec3<f32>,
    @location(11) norm_2: vec3<f32>,
};

@vertex
fn vs_outline(in: VertexIn) -> @builtin(position) vec4<f32> {
    let model = mat4x4<f32>(in.model_0, in.model_1, in.model_2, in.model_3);
    let norm_mat = mat3x3<f32>(in.norm_0, in.norm_1, in.norm_2);
    let world_p = (model * vec4<f32>(in.position, 1.0)).xyz;
    let world_n = normalize(norm_mat * in.normal);
    return scene.view_proj * vec4<f32>(world_p + world_n * params.width_pad.x, 1.0);
}

@fragment
fn fs_outline() -> @location(0) vec4<f32> {
    return vec4<f32>(params.color.rgb, 1.0);
}
