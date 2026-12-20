// Fast silhouette mask pass for crisp GPU selection and hover outlines.

struct MaskScene {
    view_proj: mat4x4<f32>,
};

struct MaskParams {
    // R = selected mask (0 or 1), G = hovered mask (0 or 1)
    color: vec4<f32>,
    pad: vec4<f32>,
};

@group(0) @binding(0) var<uniform> scene: MaskScene;
@group(1) @binding(0) var<uniform> params: MaskParams;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(5) model_0: vec4<f32>,
    @location(6) model_1: vec4<f32>,
    @location(7) model_2: vec4<f32>,
    @location(8) model_3: vec4<f32>,
};

@vertex
fn vs_mask(in: VertexIn) -> @builtin(position) vec4<f32> {
    let model = mat4x4<f32>(in.model_0, in.model_1, in.model_2, in.model_3);
    return scene.view_proj * model * vec4<f32>(in.position, 1.0);
}

@fragment
fn fs_mask() -> @location(0) vec4<f32> {
    return params.color;
}
