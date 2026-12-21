// Pass 4: Post-Tonemap Display-sRGB FXAA 3.11 PC Quality + Crisp Selection/Hover Outlines.
// Runs AFTER perceptual tone-mapping and sRGB encoding so luminance contrasts match human
// perception across dark and bright themes. When combined with 4x MSAA, `subpix_quality = 0.0`
// preserves 100% of interior texture/dial sharpness while walking up to ~27.5 px along
// shallow-slope geometric staircases to erase residual edge zig-zags.

struct FxaaUniform {
    // x = subpix_quality (0.0 on 4x MSAA edge-only; 0.35 on 1x MSAA),
    // y = edge_threshold, z = edge_threshold_min, w = outline_px
    params: vec4<f32>,
    // x = transparent_bg (>0.5), yzw = reserved
    flags: vec4<f32>,
    // sRGB display RGBA for selected object silhouette outline
    sel_color: vec4<f32>,
    // sRGB display RGBA for hovered object silhouette outline
    hov_color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> fxaa: FxaaUniform;
@group(0) @binding(1) var color_tex: texture_2d<f32>;
@group(0) @binding(2) var color_sampler: sampler;
@group(0) @binding(3) var selection_mask_tex: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fxaa(@builtin(vertex_index) vi: u32) -> VsOut {
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}

fn srgb_luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

fn sample_outline_overlay(uv: vec2<f32>, texel: vec2<f32>, radius_px: f32) -> vec2<f32> {
    let center = textureSampleLevel(selection_mask_tex, color_sampler, uv, 0.0).rg;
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
        let s_in = textureSampleLevel(selection_mask_tex, color_sampler, uv + dirs[k] * texel * r_inner, 0.0).rg;
        let s_out = textureSampleLevel(selection_mask_tex, color_sampler, uv + dirs[k] * texel * r_outer, 0.0).rg;
        inner_max = max(inner_max, s_in);
        outer_sum += s_out;
    }
    let outer_avg = outer_sum / 12.0;
    let edge = clamp(max(inner_max * 0.96, smoothstep(vec2<f32>(0.06), vec2<f32>(0.52), outer_avg)), vec2<f32>(0.0), vec2<f32>(1.0));
    return edge * clamp(vec2<f32>(1.0) - center, vec2<f32>(0.0), vec2<f32>(1.0));
}

@fragment
fn fs_fxaa(in: VsOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(color_tex));
    let texel = 1.0 / max(dims, vec2<f32>(1.0));
    let center = textureSampleLevel(color_tex, color_sampler, in.uv, 0.0);
    var out_rgb = center.rgb;
    var out_a = center.a;

    // Keep transparent cutout edges untouched; apply FXAA 3.11 on opaque scene pixels.
    let skip_transparent = fxaa.flags.x > 0.5 && center.a < 0.999;
    if (!skip_transparent) {
        let l_m = srgb_luma(center.rgb);
        let l_n = srgb_luma(textureSampleLevel(color_tex, color_sampler, in.uv + vec2<f32>(0.0, -texel.y), 0.0).rgb);
        let l_s = srgb_luma(textureSampleLevel(color_tex, color_sampler, in.uv + vec2<f32>(0.0, texel.y), 0.0).rgb);
        let l_w = srgb_luma(textureSampleLevel(color_tex, color_sampler, in.uv + vec2<f32>(-texel.x, 0.0), 0.0).rgb);
        let l_e = srgb_luma(textureSampleLevel(color_tex, color_sampler, in.uv + vec2<f32>(texel.x, 0.0), 0.0).rgb);

        let l_min = min(l_m, min(min(l_n, l_s), min(l_w, l_e)));
        let l_max = max(l_m, max(max(l_n, l_s), max(l_w, l_e)));
        let l_range = l_max - l_min;

        if (l_range >= max(fxaa.params.z, l_max * fxaa.params.y)) {
            let l_nw = srgb_luma(textureSampleLevel(color_tex, color_sampler, in.uv + vec2<f32>(-texel.x, -texel.y), 0.0).rgb);
            let l_ne = srgb_luma(textureSampleLevel(color_tex, color_sampler, in.uv + vec2<f32>(texel.x, -texel.y), 0.0).rgb);
            let l_sw = srgb_luma(textureSampleLevel(color_tex, color_sampler, in.uv + vec2<f32>(-texel.x, texel.y), 0.0).rgb);
            let l_se = srgb_luma(textureSampleLevel(color_tex, color_sampler, in.uv + vec2<f32>(texel.x, texel.y), 0.0).rgb);

            let l_ns = l_n + l_s;
            let l_we = l_w + l_e;
            let l_nwc = l_nw + l_sw;
            let l_nec = l_ne + l_se;
            let l_ntop = l_nw + l_ne;
            let l_sbot = l_sw + l_se;

            let edge_horz = abs(l_nwc - 2.0 * l_w) + abs(l_ns - 2.0 * l_m) * 2.0 + abs(l_nec - 2.0 * l_e);
            let edge_vert = abs(l_ntop - 2.0 * l_n) + abs(l_we - 2.0 * l_m) * 2.0 + abs(l_sbot - 2.0 * l_s);
            let is_horz = edge_horz >= edge_vert;

            let luma1 = select(l_w, l_n, is_horz);
            let luma2 = select(l_e, l_s, is_horz);
            let grad1 = abs(luma1 - l_m);
            let grad2 = abs(luma2 - l_m);
            let is_1_steepest = grad1 >= grad2;
            // Use the full local contrast range as a floor so 4x MSAA's 1/4 coverage sub-steps
            // do not prematurely terminate the edge-span walk along shallow staircases.
            let grad_scaled = max(0.25 * max(grad1, grad2), 0.22 * l_range);

            var step_len = select(texel.x, texel.y, is_horz);
            var luma_local_avg = 0.0;
            if (is_1_steepest) {
                step_len = -step_len;
                luma_local_avg = 0.5 * (luma1 + l_m);
            } else {
                luma_local_avg = 0.5 * (luma2 + l_m);
            }

            var cur_uv = in.uv;
            if (is_horz) {
                cur_uv.y += step_len * 0.5;
            } else {
                cur_uv.x += step_len * 0.5;
            }

            let offset = select(vec2<f32>(0.0, texel.y), vec2<f32>(texel.x, 0.0), is_horz);
            var uv1 = cur_uv - offset;
            var uv2 = cur_uv + offset;
            var luma_end1 = srgb_luma(textureSampleLevel(color_tex, color_sampler, uv1, 0.0).rgb) - luma_local_avg;
            var luma_end2 = srgb_luma(textureSampleLevel(color_tex, color_sampler, uv2, 0.0).rgb) - luma_local_avg;
            var reached1 = abs(luma_end1) >= grad_scaled;
            var reached2 = abs(luma_end2) >= grad_scaled;

            let steps = array<f32, 10>(1.0, 1.0, 1.5, 2.0, 2.0, 2.0, 2.0, 4.0, 4.0, 8.0);
            for (var i: i32 = 0; i < 10; i = i + 1) {
                if (reached1 && reached2) {
                    break;
                }
                if (!reached1) {
                    uv1 -= offset * steps[i];
                    luma_end1 = srgb_luma(textureSampleLevel(color_tex, color_sampler, uv1, 0.0).rgb) - luma_local_avg;
                    reached1 = abs(luma_end1) >= grad_scaled;
                }
                if (!reached2) {
                    uv2 += offset * steps[i];
                    luma_end2 = srgb_luma(textureSampleLevel(color_tex, color_sampler, uv2, 0.0).rgb) - luma_local_avg;
                    reached2 = abs(luma_end2) >= grad_scaled;
                }
            }

            let dist1 = select(in.uv.y - uv1.y, in.uv.x - uv1.x, is_horz);
            let dist2 = select(uv2.y - in.uv.y, uv2.x - in.uv.x, is_horz);
            let is_dir1 = dist1 < dist2;
            let dist_min = min(dist1, dist2);
            let span_len = max(dist1 + dist2, 1e-5);
            let pixel_offset = -dist_min / span_len + 0.5;

            let is_luma_center_smaller = l_m < luma_local_avg;
            let correct_var = (select(luma_end2, luma_end1, is_dir1) < 0.0) != is_luma_center_smaller;
            let edge_offset = select(0.0, max(pixel_offset, 0.0), correct_var);

            var subpix_offset = 0.0;
            if (fxaa.params.x > 0.001) {
                let luma_avg = (1.0 / 12.0) * (2.0 * (l_ns + l_we) + l_nwc + l_nec);
                let subpix_1 = clamp(abs(luma_avg - l_m) / l_range, 0.0, 1.0);
                let subpix_2 = (-2.0 * subpix_1 + 3.0) * subpix_1 * subpix_1;
                subpix_offset = subpix_2 * subpix_2 * fxaa.params.x;
            }

            let final_offset = max(edge_offset, subpix_offset);
            if (final_offset > 0.001) {
                var final_uv = in.uv;
                if (is_horz) {
                    final_uv.y += final_offset * step_len;
                } else {
                    final_uv.x += final_offset * step_len;
                }
                out_rgb = textureSampleLevel(color_tex, color_sampler, final_uv, 0.0).rgb;
            }
        }
    }

    // Crisp anti-aliased GPU selection & hover silhouette outlines composited AFTER FXAA.
    if (fxaa.params.w > 0.01) {
        let edges = sample_outline_overlay(in.uv, texel, fxaa.params.w);
        let ha = edges.y * fxaa.hov_color.a;
        out_rgb = mix(out_rgb, fxaa.hov_color.rgb, ha);
        out_a = max(out_a, ha);
        let sa = edges.x * fxaa.sel_color.a;
        out_rgb = mix(out_rgb, fxaa.sel_color.rgb, sa);
        out_a = max(out_a, sa);
    }

    return vec4<f32>(out_rgb, out_a);
}
