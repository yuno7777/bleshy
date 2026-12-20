// Full-screen HDR environment sky gradient or solid studio backdrop.

struct SkyUniform {
    inv_view_proj: mat4x4<f32>,
    sky_zenith: vec4<f32>,
    sky_horizon: vec4<f32>,
    ground_color: vec4<f32>,
    // rgb = solid_bg_color, w = mode (0=sky_gradient, 1=solid, 2=transparent, 3=studio_backdrop)
    bg_mode: vec4<f32>,
};

@group(0) @binding(0) var<uniform> sky: SkyUniform;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) vi: u32) -> VsOut {
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.9999, 1.0);
    out.ndc = vec2<f32>(x, y);
    return out;
}

@fragment
fn fs_sky(in: VsOut) -> @location(0) vec4<f32> {
    let mode = i32(round(sky.bg_mode.w));
    if (mode == 2) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    if (mode == 1) {
        return vec4<f32>(sky.bg_mode.rgb, 1.0);
    }
    if (mode == 3) {
        // Subtle studio cyclorama backdrop gradient (center -> outer vignette edge).
        let radial = smoothstep(0.0, 1.35, length(in.ndc * vec2<f32>(0.82, 0.96)));
        let top_lift = clamp(in.ndc.y * 0.5 + 0.5, 0.0, 1.0);
        let grad = mix(sky.sky_horizon.rgb, sky.ground_color.rgb, radial);
        let lifted = mix(grad, sky.sky_zenith.rgb, top_lift * 0.16 * (1.0 - radial * 0.6));
        return vec4<f32>(lifted, 1.0);
    }
    let far_p = sky.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let near_p = sky.inv_view_proj * vec4<f32>(in.ndc, 0.0, 1.0);
    let dir = normalize(far_p.xyz / far_p.w - near_p.xyz / near_p.w);
    let col = select(
        mix(sky.sky_horizon.rgb * 0.72, sky.ground_color.rgb, pow(clamp(-dir.y, 0.0, 1.0), 0.5)),
        mix(sky.sky_horizon.rgb, sky.sky_zenith.rgb, pow(clamp(dir.y, 0.0, 1.0), 0.65)),
        dir.y >= 0.0
    );
    return vec4<f32>(col * 0.55, 1.0);
}
