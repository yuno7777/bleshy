// Bleshy Main Forward PBR + Stylised Toon + Diagnostic Multi-Pass Shader (WGSL)

struct LightUniform {
    // xyz = position (point/spot) or direction (directional), w = kind (0=dir, 1=point, 2=spot)
    pos_or_dir: vec4<f32>,
    // xyz = direction (spot), w = range
    spot_dir_range: vec4<f32>,
    // rgb = linear color * intensity, w = casts_shadow (>0.5)
    color_intensity: vec4<f32>,
    // x = cos_inner, y = cos_outer, z = enabled, w = unused
    cones_enabled: vec4<f32>,
};

struct SceneUniform {
    view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,         // xyz = world pos, w = near
    camera_params: vec4<f32>,      // x = far, y = render_mode (0..8), z = shadow_enabled, w = env_rotation_rad
    sky_zenith: vec4<f32>,         // rgb, w = env_intensity
    sky_horizon: vec4<f32>,        // rgb, w = ambient_fill
    ground_color: vec4<f32>,       // rgb, w = light_count (as f32)
    env_extra: vec4<f32>,          // x = has_hdri (0 or 1), yzw = reserved
    lights: array<LightUniform, 16>,
};

struct MaterialUniform {
    base_color: vec4<f32>,
    // x = metallic, y = roughness, z = normal_strength, w = ao_strength
    pbr_params: vec4<f32>,
    // rgb = emissive * strength, w = opacity
    emissive_opacity: vec4<f32>,
    // x = shading_model (0=PBR,1=Toon,2=Unlit), y = alpha_mode (0=Opaque,1=Mask,2=Blend), z = alpha_cutoff, w = clearcoat
    mode_clearcoat: vec4<f32>,
    // x = clearcoat_roughness, y = anisotropy, z = transmission, w = ior
    ext_params: vec4<f32>,
    // rgb = sheen_color, w = sheen_roughness
    sheen: vec4<f32>,
    // rgb = subsurface_color, w = subsurface_strength
    subsurface: vec4<f32>,
    // rgb = toon_shadow_tint, w = toon_bands
    toon_shadow: vec4<f32>,
    // rgb = toon_rim_color, w = toon_rim_strength
    toon_rim: vec4<f32>,
    // x = toon_rim_power, y = toon_spec_thresh, z = toon_spec_strength, w = has_normal_map (>0.5)
    toon_spec_flags: vec4<f32>,
    // xy = uv_scale, zw = uv_offset
    uv_transform: vec4<f32>,
    // x = object_id_u32, y = material_id_u32, z = tex_flags (bit0=mr, bit1=ao, bit2=emissive), w = reserved
    ids_and_flags: vec4<u32>,
};

@group(0) @binding(0) var<uniform> scene: SceneUniform;
@group(0) @binding(1) var shadow_tex: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;
@group(0) @binding(3) var env_hdri_tex: texture_2d<f32>;
@group(0) @binding(4) var env_hdri_sampler: sampler;

@group(1) @binding(0) var<uniform> mat: MaterialUniform;
@group(1) @binding(1) var base_color_tex: texture_2d<f32>;
@group(1) @binding(2) var normal_tex: texture_2d<f32>;
@group(1) @binding(3) var mr_tex: texture_2d<f32>;
@group(1) @binding(4) var ao_tex: texture_2d<f32>;
@group(1) @binding(5) var mat_sampler: sampler;
@group(1) @binding(6) var emissive_tex: texture_2d<f32>;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
    // Per-instance world transform columns (slot 1)
    @location(5) model_0: vec4<f32>,
    @location(6) model_1: vec4<f32>,
    @location(7) model_2: vec4<f32>,
    @location(8) model_3: vec4<f32>,
    // Per-instance normal matrix columns
    @location(9) norm_0: vec3<f32>,
    @location(10) norm_1: vec3<f32>,
    @location(11) norm_2: vec3<f32>,
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) world_tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
    @location(5) shadow_pos: vec4<f32>,
};

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    let model = mat4x4<f32>(in.model_0, in.model_1, in.model_2, in.model_3);
    let norm_mat = mat3x3<f32>(in.norm_0, in.norm_1, in.norm_2);
    let world_p = model * vec4<f32>(in.position, 1.0);
    let world_n = normalize(norm_mat * in.normal);
    let world_t = normalize(norm_mat * in.tangent.xyz);

    var out: VertexOut;
    out.clip_pos = scene.view_proj * world_p;
    out.world_pos = world_p.xyz;
    out.world_normal = world_n;
    out.world_tangent = vec4<f32>(world_t, in.tangent.w);
    out.uv = in.uv * mat.uv_transform.xy + mat.uv_transform.zw;
    out.color = in.color;
    // Adaptive normal offset scales cleanly with shadow frustum radius to prevent acne or peter-panning.
    let normal_off = select(0.012, scene.env_extra.y, scene.env_extra.y > 0.0);
    let shadow_p = vec4<f32>(world_p.xyz + world_n * normal_off, 1.0);
    out.shadow_pos = scene.light_view_proj * shadow_p;
    return out;
}

const PI: f32 = 3.14159265359;

fn d_ggx(n_dot_h: f32, alpha: f32) -> f32 {
    let a2 = alpha * alpha;
    let d = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    return a2 / max(PI * d * d, 1e-6);
}

fn d_ggx_aniso(n_dot_h: f32, t_dot_h: f32, b_dot_h: f32, ax: f32, ay: f32) -> f32 {
    let tx = t_dot_h / max(ax, 0.002);
    let by = b_dot_h / max(ay, 0.002);
    let d = tx * tx + by * by + n_dot_h * n_dot_h;
    return 1.0 / max(PI * ax * ay * d * d, 1e-6);
}

fn v_smith_ggx(n_dot_v: f32, n_dot_l: f32, alpha: f32) -> f32 {
    let a2 = alpha * alpha;
    let gv = n_dot_l * sqrt(n_dot_v * n_dot_v * (1.0 - a2) + a2);
    let gl = n_dot_v * sqrt(n_dot_l * n_dot_l * (1.0 - a2) + a2);
    return 0.5 / max(gv + gl, 1e-5);
}

fn f_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    let m = clamp(1.0 - cos_theta, 0.0, 1.0);
    let m2 = m * m;
    return f0 + (vec3<f32>(1.0) - f0) * (m2 * m2 * m);
}

fn f_schlick_roughness(cos_theta: f32, f0: vec3<f32>, roughness: f32) -> vec3<f32> {
    let m = clamp(1.0 - cos_theta, 0.0, 1.0);
    let m2 = m * m;
    let max_r = max(vec3<f32>(1.0 - roughness), f0);
    return f0 + (max_r - f0) * (m2 * m2 * m);
}

// Analytical studio + sky HDR IBL dome OR equirectangular HDRI environment texture lookup.
fn sample_environment_ibl(dir: vec3<f32>, roughness: f32) -> vec3<f32> {
    let c = cos(scene.camera_params.w);
    let s = sin(scene.camera_params.w);
    let d = normalize(vec3<f32>(dir.x * c - dir.z * s, dir.y, dir.x * s + dir.z * c));
    let up = clamp(d.y * 0.5 + 0.5, 0.0, 1.0);

    if (scene.env_extra.x > 0.5) {
        let u = fract(atan2(d.z, d.x) / (2.0 * PI) + 0.5);
        let v = clamp(acos(clamp(d.y, -1.0, 1.0)) / PI, 0.002, 0.998);
        let spread = roughness * roughness * 0.085;
        let c0 = textureSampleLevel(env_hdri_tex, env_hdri_sampler, vec2<f32>(u, v), 0.0).rgb;
        let c1 = textureSampleLevel(env_hdri_tex, env_hdri_sampler, vec2<f32>(fract(u + spread), clamp(v + spread * 0.5, 0.002, 0.998)), 0.0).rgb;
        let c2 = textureSampleLevel(env_hdri_tex, env_hdri_sampler, vec2<f32>(fract(u - spread), clamp(v - spread * 0.5, 0.002, 0.998)), 0.0).rgb;
        let c3 = textureSampleLevel(env_hdri_tex, env_hdri_sampler, vec2<f32>(fract(u + spread * 0.5), clamp(v - spread, 0.002, 0.998)), 0.0).rgb;
        let c4 = textureSampleLevel(env_hdri_tex, env_hdri_sampler, vec2<f32>(fract(u - spread * 0.5), clamp(v + spread, 0.002, 0.998)), 0.0).rgb;
        let filtered = c0 * 0.36 + (c1 + c2 + c3 + c4) * 0.16;
        return filtered * scene.sky_zenith.w;
    }

    var env: vec3<f32>;
    if (d.y >= 0.0) {
        env = mix(scene.sky_horizon.rgb, scene.sky_zenith.rgb, pow(clamp(d.y, 0.0, 1.0), 0.6));
    } else {
        env = mix(scene.sky_horizon.rgb * 0.65, scene.ground_color.rgb, pow(clamp(-d.y, 0.0, 1.0), 0.45));
    }

    // Three studio softbox reflections blurred progressively by roughness so metals & clearcoats shine crisply.
    let box1_dir = normalize(vec3<f32>(0.55, 0.68, 0.48));
    let box2_dir = normalize(vec3<f32>(-0.72, 0.35, -0.58));
    let box3_dir = normalize(vec3<f32>(0.05, 0.92, -0.38));
    let sharp = mix(64.0, 2.0, roughness * roughness);
    let l1 = pow(max(dot(d, box1_dir), 0.0), sharp) * mix(2.6, 0.35, roughness);
    let l2 = pow(max(dot(d, box2_dir), 0.0), sharp * 0.7) * mix(1.4, 0.25, roughness);
    let l3 = pow(max(dot(d, box3_dir), 0.0), sharp * 0.85) * mix(1.1, 0.20, roughness);
    let horizon_strip = exp(-abs(d.y - 0.06) * mix(16.0, 2.5, roughness)) * 0.45;

    env += vec3<f32>(1.0, 0.97, 0.92) * l1
        + vec3<f32>(0.78, 0.88, 1.0) * l2
        + vec3<f32>(0.96, 0.98, 1.0) * l3
        + scene.sky_horizon.rgb * horizon_strip;
    let avg_fill = mix(scene.ground_color.rgb, scene.sky_horizon.rgb, up);
    return mix(env, avg_fill, roughness * roughness * 0.55) * scene.sky_zenith.w;
}

fn sample_shadow_pcf(shadow_pos: vec4<f32>) -> f32 {
    let proj = shadow_pos.xyz / max(shadow_pos.w, 1e-5);
    let uv = vec2<f32>(proj.x * 0.5 + 0.5, 0.5 - proj.y * 0.5);
    let dims = vec2<f32>(textureDimensions(shadow_tex));
    let texel = 1.0 / max(dims, vec2<f32>(1.0));
    let depth_bias = select(0.0018, scene.env_extra.z, scene.env_extra.z > 0.0);
    let depth = clamp(proj.z - depth_bias, 0.0, 1.0);
    let uv_c = clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999));

    // Smooth 12-tap dual-ring PCF with hardware bilinear comparison filtering.
    let taps = array<vec2<f32>, 12>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(0.95, 0.35),
        vec2<f32>(-0.95, -0.35),
        vec2<f32>(-0.35, 0.95),
        vec2<f32>(0.35, -0.95),
        vec2<f32>(1.55, 1.15),
        vec2<f32>(-1.55, 1.15),
        vec2<f32>(1.55, -1.15),
        vec2<f32>(-1.55, -1.15),
        vec2<f32>(0.0, 1.85),
        vec2<f32>(1.85, 0.0),
        vec2<f32>(-1.85, 0.0),
    );
    var acc = 0.0;
    for (var k: i32 = 0; k < 12; k = k + 1) {
        let offset = taps[k] * texel * 1.15;
        acc += textureSampleCompareLevel(
            shadow_tex,
            shadow_sampler,
            clamp(uv_c + offset, vec2<f32>(0.0), vec2<f32>(1.0)),
            depth,
        );
    }
    let in_bounds = uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0 && proj.z >= 0.0 && proj.z <= 1.0;
    let enabled = scene.camera_params.z > 0.5 && in_bounds;
    return select(1.0, acc / 12.0, enabled);
}

fn encode_id_color(id: u32) -> vec3<f32> {
    let r = f32((id * 67u + 37u) % 240u + 15u) / 255.0;
    let g = f32((id * 139u + 71u) % 240u + 15u) / 255.0;
    let b = f32((id * 211u + 19u) % 240u + 15u) / 255.0;
    return vec3<f32>(r, g, b);
}

// __BLESHY_MATERIAL_GRAPH_DECL__

@fragment
fn fs_main(in: VertexOut, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    let tex_albedo = textureSample(base_color_tex, mat_sampler, in.uv);
    var albedo_rgba = mat.base_color * tex_albedo * in.color;
    var alpha = albedo_rgba.a * mat.emissive_opacity.w;

    // Screen-space geometric normal variance computed in uniform control flow
    // (Tokuyoshi & Kaplanyan specular antialiasing for curved bevels and rims).
    let n_unit = normalize(in.world_normal);
    let dndx = dpdx(n_unit);
    let dndy = dpdy(n_unit);
    let geom_n_var = min(0.5 * (dot(dndx, dndx) + dot(dndy, dndy)), 0.16);

    // Alpha mask cutout
    let alpha_mode = i32(round(mat.mode_clearcoat.y));
    if (alpha_mode == 1 && alpha < mat.mode_clearcoat.z) {
        discard;
    }

    // Normal mapping with double-sided flip
    var n_geom = n_unit;
    if (!is_front) {
        n_geom = -n_geom;
    }
    let t_ortho = normalize(in.world_tangent.xyz - n_geom * dot(n_geom, in.world_tangent.xyz));
    let b_ortho = normalize(cross(n_geom, t_ortho) * in.world_tangent.w);
    var n = n_geom;
    if (mat.toon_spec_flags.w > 0.5) {
        let nm = textureSample(normal_tex, mat_sampler, in.uv).xyz * 2.0 - vec3<f32>(1.0);
        let scaled = normalize(vec3<f32>(nm.xy * mat.pbr_params.z, max(nm.z, 0.05)));
        n = normalize(t_ortho * scaled.x + b_ortho * scaled.y + n_geom * scaled.z);
    }

    let mr_sample = textureSample(mr_tex, mat_sampler, in.uv);
    let ao_sample = textureSample(ao_tex, mat_sampler, in.uv);
    let em_sample = textureSample(emissive_tex, mat_sampler, in.uv);
    var roughness = clamp(mat.pbr_params.y, 0.04, 1.0);
    var metallic = clamp(mat.pbr_params.x, 0.0, 1.0);
    if ((mat.ids_and_flags.z & 1u) != 0u) {
        roughness = clamp(roughness * mr_sample.g, 0.04, 1.0);
        metallic = clamp(metallic * mr_sample.b, 0.0, 1.0);
    }
    var ao = 1.0;
    if ((mat.ids_and_flags.z & 2u) != 0u) {
        ao = mix(1.0, ao_sample.r, mat.pbr_params.w);
    }
    var emissive = mat.emissive_opacity.rgb;
    if ((mat.ids_and_flags.z & 4u) != 0u) {
        emissive *= em_sample.rgb;
    }
    // __BLESHY_MATERIAL_GRAPH_CALL__

    let render_mode = i32(round(scene.camera_params.y));
    if (render_mode == 1) {
        // Unlit base colour
        return vec4<f32>(albedo_rgba.rgb, 1.0);
    }
    if (render_mode == 2) {
        // Linearized normalized depth [0 = near, 1 = far]
        let dist = length(scene.camera_pos.xyz - in.world_pos);
        let d_norm = clamp((dist - scene.camera_pos.w) / max(scene.camera_params.x - scene.camera_pos.w, 1e-4), 0.0, 1.0);
        return vec4<f32>(d_norm, d_norm, d_norm, 1.0);
    }
    if (render_mode == 3) {
        // World normals [0, 1]
        return vec4<f32>(n * 0.5 + vec3<f32>(0.5), 1.0);
    }
    if (render_mode == 4) {
        return vec4<f32>(encode_id_color(mat.ids_and_flags.x), 1.0);
    }
    if (render_mode == 5) {
        return vec4<f32>(encode_id_color(mat.ids_and_flags.y), 1.0);
    }
    if (render_mode == 6) {
        return vec4<f32>(1.0, 1.0, 1.0, 1.0);
    }
    if (render_mode == 7) {
        // Wireframe clay backdrop (true triangle edges are overlaid by the LineList wireframe pipeline)
        let shade = 0.24 + 0.42 * max(dot(n, normalize(vec3<f32>(0.4, 0.8, 0.5))), 0.0);
        return vec4<f32>(shade, shade * 1.02, shade * 1.06, 1.0);
    }
    if (render_mode == 8) {
        // Ambient occlusion pass (baked AO * hemisphere cavity)
        let hemi = clamp(n.y * 0.25 + 0.75, 0.35, 1.0);
        let v_ao = ao * hemi;
        return vec4<f32>(v_ao, v_ao, v_ao, 1.0);
    }

    let shading_model = i32(round(mat.mode_clearcoat.x));
    if (shading_model == 2) {
        return vec4<f32>(albedo_rgba.rgb + emissive, alpha);
    }

    let v = normalize(scene.camera_pos.xyz - in.world_pos);
    let n_dot_v = max(dot(n, v), 1e-4);
    let shadow = sample_shadow_pcf(in.shadow_pos);
    let light_count = min(i32(round(scene.ground_color.w)), 16);

    // Stylised Toon / Cel Shading pipeline (Section 38 — energy-balanced cel ramp)
    if (shading_model == 1) {
        let bands = max(mat.toon_shadow.w, 2.0);
        var key_ramp = 0.0;
        var key_tint = vec3<f32>(1.0);
        var fill_lift = vec3<f32>(0.0);
        var spec_total = vec3<f32>(0.0);
        var has_key = false;

        for (var i: i32 = 0; i < light_count; i = i + 1) {
            let light = scene.lights[i];
            if (light.cones_enabled.z < 0.5) {
                continue;
            }
            let kind = i32(round(light.pos_or_dir.w));
            var l_dir = normalize(-light.pos_or_dir.xyz);
            var atten = 1.0;
            if (kind != 0) {
                let to_l = light.pos_or_dir.xyz - in.world_pos;
                let dist = length(to_l);
                l_dir = to_l / max(dist, 1e-4);
                let r = max(light.spot_dir_range.w, 0.1);
                let fall = clamp(1.0 - dist / r, 0.0, 1.0);
                atten = (fall * fall) / (1.0 + dist * dist * 0.25);
            }
            let vis = select(1.0, shadow, light.color_intensity.w > 0.5);
            let l_max = max(max(light.color_intensity.r, light.color_intensity.g), max(light.color_intensity.b, 1.0));
            let norm_col = light.color_intensity.rgb / l_max;
            let raw_ndl = dot(n, l_dir);

            if (!has_key) {
                has_key = true;
                // Map directional dot cleanly across terminator [-0.15, 0.85] -> [0, 1]
                let lit_raw = clamp((raw_ndl + 0.15) * vis, 0.0, 1.0);
                let stepped = floor(lit_raw * bands) / max(bands - 1.0, 1.0);
                let soft_term = smoothstep(0.18, 0.34, lit_raw);
                key_ramp = clamp(soft_term * 0.55 + stepped * 0.45, 0.0, 1.0);
                key_tint = mix(vec3<f32>(1.0), norm_col, 0.45);
            } else {
                // Secondary/fill lights gently lift shadows without blowing out highlights
                let fill_ndl = max(raw_ndl, 0.0) * atten * vis;
                fill_lift += norm_col * fill_ndl * 0.16;
            }

            let h = normalize(l_dir + v);
            let spec_band = smoothstep(
                mat.toon_spec_flags.y - 0.03,
                mat.toon_spec_flags.y + 0.03,
                pow(max(dot(n, h), 0.0), 36.0)
            ) * mat.toon_spec_flags.z * vis * select(0.35, 1.0, i == 0);
            spec_total += norm_col * spec_band * atten;
        }

        let shadow_col = albedo_rgba.rgb * mat.toon_shadow.rgb;
        let cel_base = mix(shadow_col, albedo_rgba.rgb * key_tint, key_ramp);
        let fill_clamped = min(fill_lift, vec3<f32>(0.24));
        let hemi = clamp(n.y * 0.5 + 0.5, 0.0, 1.0);
        let env_fill = albedo_rgba.rgb * mix(scene.ground_color.rgb, scene.sky_zenith.rgb, hemi) * (scene.sky_horizon.w * 0.14);
        let rim_mask = 0.35 + 0.65 * key_ramp;
        let rim = pow(clamp(1.0 - n_dot_v, 0.0, 1.0), max(mat.toon_spec_flags.x, 1.2)) * mat.toon_rim.w * rim_mask;
        let out_rgb = cel_base * (vec3<f32>(1.0) + fill_clamped) + env_fill + spec_total * 0.45 + mat.toon_rim.rgb * rim * 0.55 + emissive;
        return vec4<f32>(out_rgb * ao, alpha);
    }

    // Physically Based Metallic-Roughness BRDF + Clearcoat + Anisotropy + Sheen + SSS
    let f0 = mix(vec3<f32>(0.04), albedo_rgba.rgb, metallic);
    let spec_roughness = sqrt(clamp(roughness * roughness + geom_n_var, 0.0016, 1.0));
    let alpha_r = max(spec_roughness * spec_roughness, 0.002);
    let aniso = clamp(mat.ext_params.y, -0.95, 0.95);
    let ax = max(alpha_r * (1.0 + aniso), 0.002);
    let ay = max(alpha_r * (1.0 - aniso), 0.002);
    let clearcoat = clamp(mat.mode_clearcoat.w, 0.0, 1.0);
    let cc_roughness = sqrt(clamp(mat.ext_params.x * mat.ext_params.x + geom_n_var, 0.0016, 1.0));
    let cc_alpha = max(cc_roughness * cc_roughness, 0.004);

    var lo = vec3<f32>(0.0);
    for (var i: i32 = 0; i < light_count; i = i + 1) {
        let light = scene.lights[i];
        if (light.cones_enabled.z < 0.5) {
            continue;
        }
        let kind = i32(round(light.pos_or_dir.w));
        var l_dir = normalize(-light.pos_or_dir.xyz);
        var atten = 1.0;
        if (kind == 1 || kind == 2) {
            let to_l = light.pos_or_dir.xyz - in.world_pos;
            let dist = length(to_l);
            l_dir = to_l / max(dist, 1e-4);
            let range = max(light.spot_dir_range.w, 0.1);
            let win = clamp(1.0 - pow(dist / range, 4.0), 0.0, 1.0);
            atten = (win * win) / (dist * dist + 0.5);
            if (kind == 2) {
                let spot_cos = dot(-l_dir, normalize(light.spot_dir_range.xyz));
                let cone = clamp((spot_cos - light.cones_enabled.y) / max(light.cones_enabled.x - light.cones_enabled.y, 1e-4), 0.0, 1.0);
                atten *= cone * cone;
            }
        }
        let vis = select(1.0, shadow, light.color_intensity.w > 0.5);
        let radiance = light.color_intensity.rgb * atten * vis;
        let n_dot_l = max(dot(n, l_dir), 0.0);

        // Wrap-diffuse subsurface scattering approximation for skin
        if (mat.subsurface.w > 0.01) {
            let wrap = clamp((dot(n, l_dir) + 0.45) / 1.45, 0.0, 1.0);
            let back = pow(clamp(dot(v, -l_dir + n * 0.35), 0.0, 1.0), 3.0) * 0.35;
            lo += albedo_rgba.rgb * mat.subsurface.rgb * (wrap * 0.25 + back) * mat.subsurface.w * radiance;
        }

        if (n_dot_l <= 0.0) {
            continue;
        }
        let h = normalize(v + l_dir);
        let n_dot_h = max(dot(n, h), 0.0);
        let v_dot_h = max(dot(v, h), 0.0);

        let f = f_schlick(v_dot_h, f0);
        let d_term = select(
            d_ggx(n_dot_h, alpha_r),
            d_ggx_aniso(n_dot_h, dot(t_ortho, h), dot(b_ortho, h), ax, ay),
            abs(aniso) > 0.02
        );
        let vis_term = v_smith_ggx(n_dot_v, n_dot_l, alpha_r);
        let specular = min(d_term * vis_term * f, vec3<f32>(6.0));

        let kd = (vec3<f32>(1.0) - f) * (1.0 - metallic);
        var contrib = (kd * albedo_rgba.rgb / PI + specular) * radiance * n_dot_l;

        // Clearcoat secondary dielectric lobe
        if (clearcoat > 0.01) {
            let d_cc = d_ggx(n_dot_h, cc_alpha);
            let v_cc = v_smith_ggx(n_dot_v, n_dot_l, cc_alpha);
            let f_cc = f_schlick(v_dot_h, vec3<f32>(0.04)) * clearcoat;
            contrib = contrib * (vec3<f32>(1.0) - f_cc) + d_cc * v_cc * f_cc * radiance * n_dot_l;
        }

        // Grazing cloth sheen approximation
        let sheen_luma = mat.sheen.r + mat.sheen.g + mat.sheen.b;
        if (sheen_luma > 0.01) {
            let grazing = pow(clamp(1.0 - n_dot_v, 0.0, 1.0), mix(4.0, 1.8, mat.sheen.w));
            contrib += mat.sheen.rgb * grazing * 0.22 * radiance * n_dot_l;
        }

        lo += contrib;
    }

    // Image-Based Lighting (diffuse irradiance + roughness-modulated specular reflection)
    let r_dir = reflect(-v, n);
    let f_ibl = f_schlick_roughness(n_dot_v, f0, spec_roughness);
    let kd_ibl = (vec3<f32>(1.0) - f_ibl) * (1.0 - metallic);
    let irr = sample_environment_ibl(n, 0.92);
    let prefiltered = sample_environment_ibl(r_dir, spec_roughness);
    let env_diffuse = kd_ibl * albedo_rgba.rgb * irr * 0.65;
    let env_spec = prefiltered * (f_ibl * (1.0 - spec_roughness * 0.45));
    var ambient = (env_diffuse + env_spec + albedo_rgba.rgb * scene.sky_horizon.w * (1.0 - metallic)) * ao;

    if (clearcoat > 0.01) {
        let cc_refl = sample_environment_ibl(r_dir, cc_roughness);
        let f_cc_ibl = f_schlick_roughness(n_dot_v, vec3<f32>(0.04), cc_roughness) * clearcoat;
        ambient += cc_refl * f_cc_ibl * ao;
    }

    var final_rgb = lo + ambient + emissive;
    var final_alpha = alpha;

    // Fresnel glass transmission approximation
    if (mat.ext_params.z > 0.05 && alpha_mode == 2) {
        let fresnel = f_schlick(n_dot_v, vec3<f32>(0.04)).x;
        let glass_refl = sample_environment_ibl(r_dir, roughness) * (0.4 + 0.9 * fresnel);
        final_rgb = mix(final_rgb, glass_refl + lo, clamp(fresnel * 0.85, 0.0, 1.0));
        final_alpha = clamp(alpha + fresnel * 0.65, 0.12, 0.96);
    }

    return vec4<f32>(final_rgb, final_alpha);
}
