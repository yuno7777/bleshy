// Full-screen HDR Post-Processing: Screen-Space Depth AO, Bloom Glow, Exposure,
// White Balance, ACES/AgX/Reinhard Tone Mapping, FXAA, and Linear -> sRGB Display Encoding.
// Completely bypassed (linear passthrough) when `params.y > 0.5` (diagnostic passes).

struct PostUniform {
    // x = exposure, y = bypass_tonemap (diagnostic pass), z = tonemap_op (0=None,1=ACES,2=AgX,3=Reinhard), w = bloom_strength
    params: vec4<f32>,
    // x = ssao_strength, y = fxaa_enabled, z = near, w = far
    effects: vec4<f32>,
    // rgb = white_balance multipliers, w = transparent_bg
    white_balance: vec4<f32>,
};

@group(0) @binding(0) var<uniform> post: PostUniform;
@group(0) @binding(1) var hdr_tex: texture_2d<f32>;
@group(0) @binding(2) var depth_tex: texture_depth_2d;
@group(0) @binding(3) var post_sampler: sampler;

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

fn linearize_depth(z: f32, near: f32, far: f32) -> f32 {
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

@fragment
fn fs_post(in: VsOut) -> @location(0) vec4<f32> {
    let base = textureSample(hdr_tex, post_sampler, in.uv);
    // Diagnostic pass bypass: emit uncontaminated exact linear values directly.
    if (post.params.y > 0.5) {
        return clamp(base, vec4<f32>(0.0), vec4<f32>(1.0));
    }

    let dims = vec2<f32>(textureDimensions(hdr_tex));
    let texel = 1.0 / max(dims, vec2<f32>(1.0));
    var rgb = base.rgb;

    // Optional FXAA luminance-guided smoothing
    if (post.effects.y > 0.5) {
        let c_n = textureSample(hdr_tex, post_sampler, in.uv + vec2<f32>(0.0, -texel.y)).rgb;
        let c_s = textureSample(hdr_tex, post_sampler, in.uv + vec2<f32>(0.0, texel.y)).rgb;
        let c_w = textureSample(hdr_tex, post_sampler, in.uv + vec2<f32>(-texel.x, 0.0)).rgb;
        let c_e = textureSample(hdr_tex, post_sampler, in.uv + vec2<f32>(texel.x, 0.0)).rgb;
        let l_c = luma(rgb);
        let l_min = min(l_c, min(min(luma(c_n), luma(c_s)), min(luma(c_w), luma(c_e))));
        let l_max = max(l_c, max(max(luma(c_n), luma(c_s)), max(luma(c_w), luma(c_e))));
        let contrast = l_max - l_min;
        if (contrast > max(0.05, l_max * 0.12)) {
            let avg = (c_n + c_s + c_w + c_e) * 0.25;
            rgb = mix(rgb, avg, clamp(contrast * 1.4, 0.0, 0.6));
        }
    }

    // Lightweight screen-space depth occlusion (SSAO)
    if (post.effects.x > 0.01 && base.a > 0.05) {
        let px = vec2<i32>(clamp(in.uv * dims, vec2<f32>(0.0), dims - vec2<f32>(1.0)));
        let z0 = textureLoad(depth_tex, px, 0);
        if (z0 < 0.999) {
            let d0 = linearize_depth(z0, post.effects.z, post.effects.w);
            let offsets = array<vec2<i32>, 8>(
                vec2<i32>(3, 0), vec2<i32>(-3, 0), vec2<i32>(0, 3), vec2<i32>(0, -3),
                vec2<i32>(2, 2), vec2<i32>(-2, 2), vec2<i32>(2, -2), vec2<i32>(-2, -2)
            );
            var occ = 0.0;
            let max_i = vec2<i32>(dims) - vec2<i32>(1);
            for (var k: i32 = 0; k < 8; k = k + 1) {
                let sp = clamp(px + offsets[k] * 2, vec2<i32>(0), max_i);
                let ds = linearize_depth(textureLoad(depth_tex, sp, 0), post.effects.z, post.effects.w);
                let delta = d0 - ds;
                if (delta > 0.015 && delta < 0.35) {
                    occ += 1.0 - delta / 0.35;
                }
            }
            let ao = clamp(1.0 - (occ / 8.0) * post.effects.x, 0.35, 1.0);
            rgb *= ao;
        }
    }

    // Soft HDR bloom glow (tight 3x3 tent kernel eliminates sparse tap dots)
    if (post.params.w > 0.005) {
        var bloom = vec3<f32>(0.0);
        let taps = array<vec2<f32>, 8>(
            vec2<f32>(1.0, 0.0), vec2<f32>(-1.0, 0.0), vec2<f32>(0.0, 1.0), vec2<f32>(0.0, -1.0),
            vec2<f32>(1.5, 1.5), vec2<f32>(-1.5, 1.5), vec2<f32>(1.5, -1.5), vec2<f32>(-1.5, -1.5)
        );
        for (var k: i32 = 0; k < 8; k = k + 1) {
            let s = textureSample(hdr_tex, post_sampler, in.uv + taps[k] * texel * 1.5).rgb;
            bloom += clamp(s - vec3<f32>(1.1), vec3<f32>(0.0), vec3<f32>(2.5));
        }
        rgb += (bloom / 8.0) * post.params.w;
    }

    // Exposure + white balance
    rgb = max(rgb * post.params.x * post.white_balance.rgb, vec3<f32>(0.0));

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
    return vec4<f32>(linear_to_srgb(rgb), base.a);
}
