// Analytic anti-aliased 3D studio floor grid + directional PCF shadow catcher.

struct LightUniform {
    pos_or_dir: vec4<f32>,
    spot_dir_range: vec4<f32>,
    color_intensity: vec4<f32>,
    cones_enabled: vec4<f32>,
};

struct SceneUniform {
    view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    camera_params: vec4<f32>,
    sky_zenith: vec4<f32>,
    sky_horizon: vec4<f32>,
    ground_color: vec4<f32>,
    env_extra: vec4<f32>,
    lights: array<LightUniform, 16>,
};

struct GroundUniform {
    // xy = center_xz, z = y_offset, w = fade_radius
    plane: vec4<f32>,
    // x = grid_scale, y = show_grid (>0.5), z = shadow_opacity, w = line_width_scale
    params: vec4<f32>,
    minor_color: vec4<f32>,
    major_color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> scene: SceneUniform;
@group(0) @binding(1) var shadow_tex: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;
@group(0) @binding(3) var env_hdri_tex: texture_2d<f32>;
@group(0) @binding(4) var env_hdri_sampler: sampler;

@group(1) @binding(0) var<uniform> ground: GroundUniform;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) shadow_pos: vec4<f32>,
};

@vertex
fn vs_ground(@builtin(vertex_index) vi: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    let c = corners[vi];
    let r = max(ground.plane.w, 1.0);
    let wp = vec3<f32>(
        ground.plane.x + c.x * r,
        ground.plane.z,
        ground.plane.y + c.y * r,
    );
    var out: VsOut;
    out.clip_pos = scene.view_proj * vec4<f32>(wp, 1.0);
    out.world_pos = wp;
    let bias_y = select(0.002, scene.env_extra.y * 0.5, scene.env_extra.y > 0.0);
    out.shadow_pos = scene.light_view_proj * vec4<f32>(wp + vec3<f32>(0.0, bias_y, 0.0), 1.0);
    return out;
}

fn sample_ground_shadow(shadow_pos: vec4<f32>) -> f32 {
    let proj = shadow_pos.xyz / max(shadow_pos.w, 1e-5);
    let uv = vec2<f32>(proj.x * 0.5 + 0.5, 0.5 - proj.y * 0.5);
    let dims = vec2<f32>(textureDimensions(shadow_tex));
    let texel = 1.0 / max(dims, vec2<f32>(1.0));
    let depth_bias = select(0.0014, scene.env_extra.z, scene.env_extra.z > 0.0);
    let depth = clamp(proj.z - depth_bias, 0.0, 1.0);
    let uv_clamped = clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999));

    // Soft 12-tap Vogel-disk PCF for velvety studio floor contact shadows.
    let taps = array<vec2<f32>, 12>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.2, 0.0),
        vec2<f32>(-1.2, 0.0),
        vec2<f32>(0.0, 1.2),
        vec2<f32>(0.0, -1.2),
        vec2<f32>(1.65, 1.65),
        vec2<f32>(-1.65, 1.65),
        vec2<f32>(1.65, -1.65),
        vec2<f32>(-1.65, -1.65),
        vec2<f32>(2.4, 0.7),
        vec2<f32>(-2.4, -0.7),
        vec2<f32>(0.7, -2.4),
    );
    var acc = 0.0;
    for (var k: i32 = 0; k < 12; k = k + 1) {
        acc += textureSampleCompareLevel(
            shadow_tex,
            shadow_sampler,
            clamp(uv_clamped + taps[k] * texel * 1.45, vec2<f32>(0.0), vec2<f32>(1.0)),
            depth,
        );
    }
    let in_bounds = uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0 && proj.z >= 0.0 && proj.z <= 1.0;
    let enabled = scene.camera_params.z > 0.5 && in_bounds;
    return select(1.0, acc / 12.0, enabled);
}

@fragment
fn fs_ground(in: VsOut) -> @location(0) vec4<f32> {
    // Compute derivatives in uniform control flow before any conditional discard.
    let xz = in.world_pos.xz;
    let d_xz = max(fwidth(xz), vec2<f32>(1e-5));
    let shadow_vis = sample_ground_shadow(in.shadow_pos);

    let r = max(ground.plane.w, 1.0);
    let dist = length(xz - ground.plane.xy);
    let radial = 1.0 - smoothstep(r * 0.25, r * 0.96, dist);

    let view_vec = scene.camera_pos.xyz - in.world_pos;
    let view_dir = normalize(view_vec);
    let grazing = smoothstep(0.015, 0.14, abs(view_dir.y));

    var grid_rgb = vec3<f32>(0.0);
    var grid_a = 0.0;

    if (ground.params.y > 0.5) {
        let spacing = max(ground.params.x, 1e-4);
        let major_spacing = spacing * 5.0;
        let lw = max(ground.params.w, 0.75);

        let p_minor = xz / spacing;
        let dp_minor = max(d_xz / spacing, vec2<f32>(1e-5));
        let g_minor = abs(fract(p_minor - 0.5) - 0.5) / dp_minor;
        let minor_line = (1.0 - min(min(g_minor.x, g_minor.y) / lw, 1.0))
            * clamp(1.0 - max(dp_minor.x, dp_minor.y) * 0.45, 0.0, 1.0);

        let p_major = xz / major_spacing;
        let dp_major = max(d_xz / major_spacing, vec2<f32>(1e-5));
        let g_major = abs(fract(p_major - 0.5) - 0.5) / dp_major;
        let major_line = (1.0 - min(min(g_major.x, g_major.y) / (lw * 1.25), 1.0))
            * clamp(1.0 - max(dp_major.x, dp_major.y) * 0.35, 0.0, 1.0);

        // Subtle world X (z == 0) and Z (x == 0) axes anchored at origin.
        let axis_x = (1.0 - min(abs(xz.y) / (d_xz.y * lw * 1.45), 1.0)) * select(0.0, 1.0, abs(xz.y) < major_spacing * 0.5);
        let axis_z = (1.0 - min(abs(xz.x) / (d_xz.x * lw * 1.45), 1.0)) * select(0.0, 1.0, abs(xz.x) < major_spacing * 0.5);

        let fade = radial * grazing;
        let m_a = minor_line * ground.minor_color.a * fade;
        let M_a = major_line * ground.major_color.a * fade;

        var col = ground.minor_color.rgb;
        var alpha = m_a;
        if (M_a > alpha) {
            col = ground.major_color.rgb;
            alpha = M_a;
        }
        let ax_a = axis_x * 0.42 * fade;
        let az_a = axis_z * 0.42 * fade;
        if (ax_a > alpha) {
            col = vec3<f32>(0.68, 0.16, 0.18);
            alpha = ax_a;
        }
        if (az_a > alpha) {
            col = vec3<f32>(0.16, 0.38, 0.72);
            alpha = az_a;
        }
        grid_rgb = col;
        grid_a = alpha;
    }

    let shadow_a = clamp((1.0 - shadow_vis) * ground.params.z * radial, 0.0, 0.82);
    let shadow_rgb = vec3<f32>(0.012, 0.014, 0.020);

    // Composite soft floor shadow over grid lines cleanly.
    let out_a = shadow_a + grid_a * (1.0 - shadow_a);
    if (out_a < 0.001) {
        discard;
    }
    let out_premul = shadow_rgb * shadow_a + grid_rgb * grid_a * (1.0 - shadow_a);
    return vec4<f32>(out_premul / max(out_a, 1e-5), out_a);
}
