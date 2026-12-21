// Full-screen HDR Post-Processing (4x MSAA Perceptual Resolve):
// Tone-maps and sRGB-encodes each of the 4 MSAA subsamples BEFORE averaging so high-contrast
// edges against bright HDR light-theme backdrops, white walls, and specular highlights resolve
// with exact 0/25/50/75/100% perceptual coverage instead of collapsing toward white.

struct PostUniform {
    // x = exposure, y = bypass_tonemap, z = tonemap_op (0=None,1=ACES,2=AgX,3=Reinhard), w = bloom_strength
    params: vec4<f32>,
    // x = ssao_strength, y = defer_outlines (>0.5 when Pass 4 sRGB FXAA composites outlines), z = near, w = far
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
@group(0) @binding(5) var hdr_msaa_tex: texture_multisampled_2d<f32>;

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

fn tonemap_to_srgb(hdr_rgb: vec3<f32>, vig: f32) -> vec3<f32> {
    var rgb = max(hdr_rgb * post.params.x * post.white_balance.rgb, vec3<f32>(0.0)) * vig;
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
    return linear_to_srgb(rgb);
}

@fragment
fn fs_post_msaa(in: VsOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(hdr_tex));
    let texel = 1.0 / max(dims, vec2<f32>(1.0));
    let max_i = vec2<i32>(dims) - vec2<i32>(1);
    let px = clamp(vec2<i32>(in.uv * dims), vec2<i32>(0), max_i);

    // Silhouette-safe depth SSAO (interior crevices only; outer foreground-vs-sky silhouettes stay uncontaminated).
    var ao = 1.0;
    if (post.effects.x > 0.01) {
        let z0 = textureLoad(depth_tex, px, 0);
        let z_n = textureLoad(depth_tex, clamp(px + vec2<i32>(0, -1), vec2<i32>(0), max_i), 0);
        let z_s = textureLoad(depth_tex, clamp(px + vec2<i32>(0, 1), vec2<i32>(0), max_i), 0);
        let z_w = textureLoad(depth_tex, clamp(px + vec2<i32>(-1, 0), vec2<i32>(0), max_i), 0);
        let z_e = textureLoad(depth_tex, clamp(px + vec2<i32>(1, 0), vec2<i32>(0), max_i), 0);
        let near_sky = max(max(z_n, z_s), max(z_w, z_e)) >= 0.999;
        if (z0 < 0.999 && !near_sky) {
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
            ao = clamp(1.0 - (occ / 16.0) * post.effects.x * 1.45, 0.32, 1.0);
        }
    }

    // Foreground-masked HDR bloom glow from the hardware-resolved HDR texture.
    var bloom_add = vec3<f32>(0.0);
    if (post.params.w > 0.005) {
        let b_scale = clamp(dims.y / 768.0, 0.75, 2.5) * 1.5;
        let taps = array<vec2<f32>, 8>(
            vec2<f32>(1.0, 0.0), vec2<f32>(-1.0, 0.0), vec2<f32>(0.0, 1.0), vec2<f32>(0.0, -1.0),
            vec2<f32>(1.5, 1.5), vec2<f32>(-1.5, 1.5), vec2<f32>(1.5, -1.5), vec2<f32>(-1.5, -1.5)
        );
        for (var k: i32 = 0; k < 8; k = k + 1) {
            let suv = clamp(in.uv + taps[k] * texel * b_scale, vec2<f32>(0.0), vec2<f32>(1.0));
            let spx = clamp(vec2<i32>(suv * dims), vec2<i32>(0), max_i);
            if (textureLoad(depth_tex, spx, 0) < 0.999) {
                let s = textureSampleLevel(hdr_tex, post_sampler, suv, 0.0).rgb;
                bloom_add += clamp(s - vec3<f32>(1.55), vec3<f32>(0.0), vec3<f32>(2.5));
            }
        }
        bloom_add = (bloom_add / 8.0) * post.params.w;
    }

    var vig = 1.0;
    if (post.viewport_fx.x > 0.001 && post.white_balance.w < 0.5) {
        let v_uv = in.uv * 2.0 - vec2<f32>(1.0);
        vig = clamp(1.0 - dot(v_uv, v_uv) * post.viewport_fx.x * 0.30, 0.76, 1.0);
    }

    var out_srgb = vec3<f32>(0.0);
    var out_a = 1.0;

    if (post.white_balance.w > 0.5) {
        // Transparent background: tone-map covered samples individually without dark-halo fringes.
        var srgb_sum = vec3<f32>(0.0);
        var alpha_sum = 0.0;
        for (var s_idx: i32 = 0; s_idx < 4; s_idx = s_idx + 1) {
            let sample = textureLoad(hdr_msaa_tex, px, s_idx);
            if (sample.a > 0.001) {
                var c = sample.rgb;
                if (sample.a < 0.999) {
                    c = c / sample.a;
                }
                srgb_sum += tonemap_to_srgb(c * ao + bloom_add, vig) * sample.a;
                alpha_sum += sample.a;
            }
        }
        out_srgb = select(vec3<f32>(0.0), srgb_sum / alpha_sum, alpha_sum > 0.001);
        out_a = alpha_sum * 0.25;
    } else {
        // Opaque backdrop: per-sample tone-mapping + linear->sRGB before 4-sample averaging.
        var srgb_sum = vec3<f32>(0.0);
        var alpha_sum = 0.0;
        for (var s_idx: i32 = 0; s_idx < 4; s_idx = s_idx + 1) {
            let sample = textureLoad(hdr_msaa_tex, px, s_idx);
            srgb_sum += tonemap_to_srgb(sample.rgb * ao + bloom_add, vig);
            alpha_sum += sample.a;
        }
        out_srgb = srgb_sum * 0.25;
        out_a = alpha_sum * 0.25;
    }

    // Composite selection/hover outlines here only when Pass 4 sRGB FXAA is not active.
    if (post.effects.y < 0.5 && post.viewport_fx.z > 0.01) {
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
