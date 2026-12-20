// Full-screen HDR Post-Processing: Resolution-Scaled Noise-Free Depth SSAO, Bloom Glow,
// Exposure, White Balance, ACES/AgX/Reinhard Tone Mapping, Directional FXAA, Studio Vignette,
// Smooth GPU Silhouette Selection/Hover Outlines, and Linear -> sRGB Display Encoding.
// Completely bypassed (linear passthrough) when `params.y > 0.5` (diagnostic passes).

struct PostUniform {
    // x = exposure, y = bypass_tonemap (diagnostic pass), z = tonemap_op (0=None,1=ACES,2=AgX,3=Reinhard), w = bloom_strength
    params: vec4<f32>,
    // x = ssao_strength, y = fxaa_enabled, z = near, w = far
    effects: vec4<f32>,
    // rgb = white_balance multipliers, w = transparent_bg
    white_balance: vec4<f32>,
    // x = vignette_strength, y = is_ortho (>0.5), z = outline_px, w = reserved
    viewport_fx: vec4<f32>,
    // sRGB display RGBA for selected object silhouette outline
    sel_color: vec4<f32>,
    // sRGB display RGBA for hovered object silhouette outline
    hov_color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> post: PostUniform;
@group(0) @binding(1) var hdr_tex: texture_2d<f32>;
@group(0) @binding(2) var depth_tex: texture_depth_2d;
@group(0) @binding(3) var post_sampler: sampler;
@group(0) @binding(4) var selection_mask_tex: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_post(@builtin(vertex_index) vi: u32) -> VsOut {
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}

fn linearize_depth(z: f32, near: f32, far: f32, is_ortho: f32) -> f32 {
    if (is_ortho > 0.5) {
        return near + z * (far - near);
    }
    return (near * far) / max(far - z * (far - near), 1e-4);
}

fn aces_filmic(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn agx_inspired(x: vec3<f32>) -> vec3<f32> {
    // Desaturating highlight roll-off inspired by Troy Sobotka's AgX
    let m = mat3x3<f32>(
        vec3<f32>(0.842479, 0.042328, 0.042376),
        vec3<f32>(0.078434, 0.878469, 0.078434),
        vec3<f32>(0.079224, 0.079166, 0.879143)
    );
    let v = max(m * x, vec3<f32>(0.0));
    let curved = v / (v + vec3<f32>(0.85));
    return clamp(pow(curved, vec3<f32>(0.92)), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn linear_to_srgb_ch(c: f32) -> f32 {
    let v = clamp(c, 0.0, 1.0);
    return select(1.055 * pow(v, 1.0 / 2.4) - 0.055, v * 12.92, v <= 0.0031308);
}

fn linear_to_srgb(rgb: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(linear_to_srgb_ch(rgb.r), linear_to_srgb_ch(rgb.g), linear_to_srgb_ch(rgb.b));
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

fn sample_outline_overlay(uv: vec2<f32>, texel: vec2<f32>, radius_px: f32) -> vec2<f32> {
    let center = textureSampleLevel(selection_mask_tex, post_sampler, uv, 0.0).rg;
    let dirs = array<vec2<f32>, 12>(
        vec2<f32>(1.0, 0.0),
        vec2<f32>(-1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, -1.0),
        vec2<f32>(0.866025, 0.5),
        vec2<f32>(-0.866025, 0.5),
        vec2<f32>(0.866025, -0.5),
        vec2<f32>(-0.866025, -0.5),
        vec2<f32>(0.5, 0.866025),
        vec2<f32>(-0.5, 0.866025),
        vec2<f32>(0.5, -0.866025),
        vec2<f32>(-0.5, -0.866025),
    );
    var inner_max = vec2<f32>(0.0);
    var outer_sum = vec2<f32>(0.0);
    let r_inner = max(radius_px * 0.55, 0.75);
    let r_outer = max(radius_px, 1.15);
    for (var k: i32 = 0; k < 12; k = k + 1) {
        let s_in = textureSampleLevel(selection_mask_tex, post_sampler, uv + dirs[k] * texel * r_inner, 0.0).rg;
        let s_out = textureSampleLevel(selection_mask_tex, post_sampler, uv + dirs[k] * texel * r_outer, 0.0).rg;
        inner_max = max(inner_max, s_in);
        outer_sum += s_out;
    }
    let outer_avg = outer_sum / 12.0;
    let edge = clamp(max(inner_max * 0.96, smoothstep(vec2<f32>(0.06), vec2<f32>(0.52), outer_avg)), vec2<f32>(0.0), vec2<f32>(1.0));
    return edge * clamp(vec2<f32>(1.0) - center, vec2<f32>(0.0), vec2<f32>(1.0));
}

@fragment
fn fs_post(in: VsOut) -> @location(0) vec4<f32> {
    let base = textureSampleLevel(hdr_tex, post_sampler, in.uv, 0.0);
    let dims = vec2<f32>(textureDimensions(hdr_tex));
    let texel = 1.0 / max(dims, vec2<f32>(1.0));

    // Diagnostic pass bypass: emit uncontaminated exact linear values directly.
    if (post.params.y > 0.5) {
        var diag = clamp(base, vec4<f32>(0.0), vec4<f32>(1.0));
        if (post.viewport_fx.z > 0.01) {
            let edges = sample_outline_overlay(in.uv, texel, post.viewport_fx.z);
            let ha = edges.y * post.hov_color.a;
            let sa = edges.x * post.sel_color.a;
            diag = vec4<f32>(mix(diag.rgb, post.hov_color.rgb, ha), max(diag.a, ha));
            diag = vec4<f32>(mix(diag.rgb, post.sel_color.rgb, sa), max(diag.a, sa));
        }
        return diag;
    }

    var rgb = base.rgb;
    // Unpremultiply MSAA-resolved edges on transparent backgrounds so light themes never show dark halos.
    if (post.white_balance.w > 0.5 && base.a > 0.001 && base.a < 0.999) {
        rgb = rgb / base.a;
    }

    // Directional edge-aligned FXAA 3.11-style antialiasing when 1x MSAA is active.
    if (post.effects.y > 0.5) {
        let c_nw = textureSampleLevel(hdr_tex, post_sampler, in.uv + vec2<f32>(-texel.x, -texel.y), 0.0).rgb;
        let c_ne = textureSampleLevel(hdr_tex, post_sampler, in.uv + vec2<f32>(texel.x, -texel.y), 0.0).rgb;
        let c_sw = textureSampleLevel(hdr_tex, post_sampler, in.uv + vec2<f32>(-texel.x, texel.y), 0.0).rgb;
        let c_se = textureSampleLevel(hdr_tex, post_sampler, in.uv + vec2<f32>(texel.x, texel.y), 0.0).rgb;
        let l_c = luma(rgb);
        let l_nw = luma(c_nw);
        let l_ne = luma(c_ne);
        let l_sw = luma(c_sw);
        let l_se = luma(c_se);
        let l_min = min(l_c, min(min(l_nw, l_ne), min(l_sw, l_se)));
        let l_max = max(l_c, max(max(l_nw, l_ne), max(l_sw, l_se)));
        let contrast = l_max - l_min;
        if (contrast > max(0.0312, l_max * 0.125)) {
            let dir_raw = vec2<f32>(
                -((l_nw + l_ne) - (l_sw + l_se)),
                (l_nw + l_sw) - (l_ne + l_se),
            );
            let dir_reduce = max((l_nw + l_ne + l_sw + l_se) * 0.03125, 1.0 / 128.0);
            let rcp_min = 1.0 / (min(abs(dir_raw.x), abs(dir_raw.y)) + dir_reduce);
            let dir = clamp(dir_raw * rcp_min, vec2<f32>(-6.0), vec2<f32>(6.0)) * texel;

            let a = 0.5 * (
                textureSampleLevel(hdr_tex, post_sampler, in.uv + dir * (1.0 / 3.0 - 0.5), 0.0).rgb
                + textureSampleLevel(hdr_tex, post_sampler, in.uv + dir * (2.0 / 3.0 - 0.5), 0.0).rgb
            );
            let b = a * 0.5 + 0.25 * (
                textureSampleLevel(hdr_tex, post_sampler, in.uv + dir * -0.5, 0.0).rgb
                + textureSampleLevel(hdr_tex, post_sampler, in.uv + dir * 0.5, 0.0).rgb
            );
            let l_b = luma(b);
            rgb = select(b, a, l_b < l_min || l_b > l_max);
        }
    }

    // Resolution-scaled, noise-free 16-tap dual-ring depth SSAO (ortho + perspective safe).
    if (post.effects.x > 0.01 && base.a > 0.05) {
        let px = vec2<i32>(clamp(in.uv * dims, vec2<f32>(0.0), dims - vec2<f32>(1.0)));
        let z0 = textureLoad(depth_tex, px, 0);
        if (z0 < 0.999) {
            let d0 = linearize_depth(z0, post.effects.z, post.effects.w, post.viewport_fx.y);
            let scale = clamp(dims.y / 768.0, 0.65, 3.0);
            let range = clamp(d0 * 0.14, 0.06, 0.65);
            let bias = range * 0.045;
            let taps = array<vec2<f32>, 16>(
                vec2<f32>(2.5, 0.0), vec2<f32>(-2.5, 0.0), vec2<f32>(0.0, 2.5), vec2<f32>(0.0, -2.5),
                vec2<f32>(1.8, 1.8), vec2<f32>(-1.8, 1.8), vec2<f32>(1.8, -1.8), vec2<f32>(-1.8, -1.8),
                vec2<f32>(6.0, 1.5), vec2<f32>(-6.0, -1.5), vec2<f32>(1.5, -6.0), vec2<f32>(-1.5, 6.0),
                vec2<f32>(4.5, 4.5), vec2<f32>(-4.5, 4.5), vec2<f32>(4.5, -4.5), vec2<f32>(-4.5, -4.5),
            );
            var occ = 0.0;
            let max_i = vec2<i32>(dims) - vec2<i32>(1);
            for (var k: i32 = 0; k < 16; k = k + 1) {
                let off = vec2<i32>(round(taps[k] * scale));
                let sp = clamp(px + off, vec2<i32>(0), max_i);
                let zs = textureLoad(depth_tex, sp, 0);
                let ds = linearize_depth(zs, post.effects.z, post.effects.w, post.viewport_fx.y);
                let delta = d0 - ds;
                if (zs < 0.999 && delta > bias && delta < range) {
                    let falloff = 1.0 - delta / range;
                    occ += falloff * falloff;
                }
            }
            let ao = clamp(1.0 - (occ / 16.0) * post.effects.x * 1.45, 0.32, 1.0);
            rgb *= ao;
        }
    }

    // Soft HDR bloom glow (tight tent kernel scaled cleanly with viewport resolution).
    if (post.params.w > 0.005) {
        var bloom = vec3<f32>(0.0);
        let b_scale = clamp(dims.y / 768.0, 0.75, 2.5) * 1.5;
        let taps = array<vec2<f32>, 8>(
            vec2<f32>(1.0, 0.0), vec2<f32>(-1.0, 0.0), vec2<f32>(0.0, 1.0), vec2<f32>(0.0, -1.0),
            vec2<f32>(1.5, 1.5), vec2<f32>(-1.5, 1.5), vec2<f32>(1.5, -1.5), vec2<f32>(-1.5, -1.5)
        );
        for (var k: i32 = 0; k < 8; k = k + 1) {
            let s = textureSampleLevel(hdr_tex, post_sampler, in.uv + taps[k] * texel * b_scale, 0.0).rgb;
            bloom += clamp(s - vec3<f32>(1.1), vec3<f32>(0.0), vec3<f32>(2.5));
        }
        rgb += (bloom / 8.0) * post.params.w;
    }

    // Exposure + white balance
    rgb = max(rgb * post.params.x * post.white_balance.rgb, vec3<f32>(0.0));

    // Subtle studio cyclorama vignette (opaque viewport backdrops only)
    if (post.viewport_fx.x > 0.001 && post.white_balance.w < 0.5) {
        let v_uv = in.uv * 2.0 - vec2<f32>(1.0);
        let vig = 1.0 - dot(v_uv, v_uv) * post.viewport_fx.x * 0.30;
        rgb *= clamp(vig, 0.76, 1.0);
    }

    // Tone mapping operator
    let tm = i32(round(post.params.z));
    if (tm == 1) {
        rgb = aces_filmic(rgb);
    } else if (tm == 2) {
        rgb = agx_inspired(rgb);
    } else if (tm == 3) {
        rgb = rgb / (rgb + vec3<f32>(1.0));
    } else {
        rgb = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    }

    // Linear -> sRGB display encoding
    var out_srgb = linear_to_srgb(rgb);
    var out_a = base.a;

    // Crisp anti-aliased GPU selection & hover silhouette outlines in display sRGB space.
    if (post.viewport_fx.z > 0.01) {
        let edges = sample_outline_overlay(in.uv, texel, post.viewport_fx.z);
        let ha = edges.y * post.hov_color.a;
        out_srgb = mix(out_srgb, post.hov_color.rgb, ha);
        out_a = max(out_a, ha);
        let sa = edges.x * post.sel_color.a;
        out_srgb = mix(out_srgb, post.sel_color.rgb, sa);
        out_a = max(out_a, sa);
    }

    return vec4<f32>(out_srgb, out_a);
}
