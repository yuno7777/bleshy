use super::*;
use bleshy_scene::LightingPreset as Light;
use bleshy_texture::{
    ProceduralTextureKind as Pattern, ProceduralTextureSpec, generate_procedural_texture,
};
const PINK: &str = "#FB437D";
impl Builder<'_> {
    pub(super) fn block(
        &mut self,
        l: &str,
        p: V,
        [width, height, depth]: V,
        c: &str,
    ) -> BleshyResult<()> {
        self.part(
            l,
            P::Box {
                width,
                height,
                depth,
            },
            p,
            Quat::IDENTITY,
            c,
        )
    }
    pub(super) fn finish(&mut self, l: &str, c: &str) -> BleshyResult<bleshy_core::MaterialId> {
        let lit = l.starts_with("lit ");
        let kind = match l {
            "cushion" | "duvet" | "rug" | "awning" | "canvas" | "pillow" | "stripe" => Kind::Cotton,
            "grip" | "tire" | "tyre" | "gasket" | "hose" => Kind::Rubber,
            "pavement" | "road" | "foundation" | "wall" => Kind::Concrete,
            "stone" => Kind::Stone,
            "lens" | "glass" => Kind::Glass,
            "vase" => Kind::Ceramic,
            "plank" | "timber" => Kind::Wood,
            _ if c == WOOD || c == "#AC7549" => Kind::Wood,
            _ if c == GOLD => Kind::Gold,
            _ if c == STEEL => Kind::BrushedSteel,
            "housing" | "armor" | "frame" | "brace" | "tank" | "drawer" => Kind::PaintedMetal,
            _ => Kind::Plastic,
        };
        let quality = self.plan.current;
        let mut side = quality.limits().texture_side;
        if self.plan.optimization == Optimization::Memory {
            side = side.min(64);
        }
        // Retain a smaller shared map if the requested level exceeds the
        // caller's per-texture budget. The allocator still enforces all limits.
        while side > 32 && self.b.check_texture_dimensions(side, side, 4).is_err() {
            side /= 2;
        }
        let key = format!("{kind:?}/{c}/{lit}/{side}");
        if let Some(&id) = self.mats.get(&key) {
            return Ok(id);
        }
        let mut m = build_preset_material(kind);
        m.base_color = LinearColor::from_hex(c)?;
        // Keep glass transmissive and preserve the color of light sources.
        if !lit && kind != Kind::Glass {
            match self.plan.style {
                Style::Indie => {
                    m.shading_model = bleshy_material::ShadingModel::Toon;
                    m.toon.shadow_tint = LinearColor::rgb(0.42, 0.37, 0.55);
                    m.toon.outline_width = 0.003;
                    m.toon.rim_strength = 0.16;
                    m.toon.specular_strength = 0.18;
                    m.base_color = m.base_color.lerp(LinearColor::rgb(1., 0.76, 0.46), 0.045);
                    m.metallic *= 0.35;
                    m.roughness = 0.72;
                }
                Style::Realistic if matches!(kind, Kind::Plastic | Kind::PaintedMetal) => {
                    m.roughness = m.roughness.max(0.48);
                }
                Style::Retro => {
                    // Quantize each channel to eight sRGB levels before export.
                    let srgb = m.base_color.to_srgb_u8();
                    let quantize =
                        |v: u8| ((v as f32 / 255. * 7.).round() * 255. / 7.).round() as u8;
                    m.base_color = LinearColor::from_srgb_u8(
                        quantize(srgb.r),
                        quantize(srgb.g),
                        quantize(srgb.b),
                        255,
                    );
                    m.metallic = 0.;
                    m.roughness = 0.9;
                }
                _ => {}
            }
        }
        if lit {
            m.emissive = m.base_color;
            m.emissive_strength = 1.2;
        }
        let pattern = match kind {
            _ if matches!(self.plan.style, Style::Indie | Style::Retro) => None,
            Kind::Wood => Some(Pattern::WoodGrain),
            Kind::Cotton => Some(Pattern::FabricWeave),
            Kind::PaintedMetal | Kind::BrushedSteel if self.aged => Some(Pattern::SurfaceScratches),
            Kind::Stone | Kind::Concrete if self.plan.style == Style::Realistic => {
                Some(Pattern::FractalNoise)
            }
            Kind::BrushedSteel if self.plan.style == Style::Realistic => Some(Pattern::Stripes),
            Kind::PaintedMetal | Kind::Plastic | Kind::Rubber
                if self.plan.style == Style::Realistic && !lit =>
            {
                Some(Pattern::Speckled)
            }
            _ => None,
        };
        if let Some(kind) = pattern
            && side > 0
        {
            let name = format!("{kind:?}-{side}");
            let tid = if let Some(&id) = self.textures.get(&name) {
                id
            } else {
                let tex = generate_procedural_texture(
                    &ProceduralTextureSpec {
                        name: name.clone(),
                        kind,
                        width: side,
                        height: side,
                        seed: self.seed.into(),
                        scale: if kind == Pattern::Stripes {
                            (side / 4) as f32
                        } else {
                            5.
                        },
                        octaves: 2 + u32::from(quality.limits().passes),
                        ramp: Some(bleshy_material::ColorRamp::two_stop(
                            LinearColor::from_hex(match kind {
                                Pattern::Stripes | Pattern::Speckled => "#E3E3E3",
                                Pattern::FractalNoise => "#B5B3AF",
                                _ => "#AD9D90",
                            })?,
                            LinearColor::from_hex("#FFFFFF")?,
                        )),
                        ..Default::default()
                    },
                    self.b,
                )?;
                let id = self.scene.add_texture_checked(tex, self.b)?;
                self.textures.insert(name, id);
                id
            };
            m.textures.base_color = Some(tid);
        }
        let id = self.scene.materials.insert_definition(m);
        self.mats.insert(key, id);
        Ok(id)
    }
    pub(super) fn group(
        &mut self,
        name: &str,
        p: V,
        yaw: f32,
        scale: f32,
        build: impl FnOnce(&mut Self) -> BleshyResult<()>,
    ) -> BleshyResult<()> {
        let path = format!("{}/{name}", self.path);
        let id = self.scene.create_object(
            &path,
            None,
            Transform {
                translation: p.into(),
                rotation: Quat::from_rotation_y(yaw),
                scale: Vec3::splat(scale),
            },
            Some(self.root),
            self.b,
        )?;
        let meta = &mut self.scene.objects.get_mut(&id).unwrap().metadata;
        meta.insert("region".into(), name.into());
        meta.insert("semantic_id".into(), format!("{}/region:{name}", self.root));
        let quality = self.plan.allocate(self.scene, id, name, &path);
        self.scene
            .objects
            .get_mut(&id)
            .unwrap()
            .metadata
            .insert("quality".into(), format!("{quality:?}").to_lowercase());
        let prev = std::mem::replace(&mut self.plan.current, quality);
        let old = std::mem::replace(&mut self.path, path);
        let parent = std::mem::replace(&mut self.root, id);
        let result = build(self);
        self.root = parent;
        self.plan.current = prev;
        self.path = old;
        result
    }
    pub(super) fn vent(&mut self, [x, y, z]: V, w: f32, n: usize) -> BleshyResult<()> {
        let n = if self.plan.current == Quality::Studio {
            n + 1
        } else {
            n
        };
        self.block("inset", [x, y, z], [w, 0.04 * n as f32, 0.014], INK)?;
        for i in 0..n {
            self.block(
                "louvre",
                [x, y + 0.04 * (i as f32 - (n - 1) as f32 * 0.5), z + 0.011],
                [w - 0.018, 0.012, 0.012],
                STEEL,
            )?;
        }
        Ok(())
    }
    pub(super) fn dial(&mut self, [x, y, z]: V, r: f32) -> BleshyResult<()> {
        if self.plan.current >= Quality::High {
            for j in -4..=4 {
                let a = j as f32 * 0.53;
                let pt = |radius: f32| {
                    [
                        x + a.sin() * r * radius,
                        y + a.cos() * r * radius,
                        z + 0.017,
                    ]
                };
                self.span("graduation", pt(0.88), pt(0.99), r * 0.019, PALE)?;
            }
        }
        self.disc("flange", [x, y, z], r, 0.026, STEEL)?;
        self.disc("grip", [x, y, z + 0.028], r * 0.83, 0.05, INK)?;
        self.block(
            "index",
            [x, y + 0.4 * r, z + 0.055],
            [0.012, r * 0.63, 0.008],
            PALE,
        )
    }
    pub(super) fn screen(&mut self, [x, y, z]: V, w: f32, h: f32) -> BleshyResult<()> {
        if self.plan.current >= Quality::High {
            for dx in [-0.466, 0.466] {
                for dy in [-0.442, 0.442] {
                    self.disc(
                        "retainer",
                        [x + w * dx, y + h * dy, z + 0.033],
                        h * 0.016,
                        0.012,
                        STEEL,
                    )?;
                }
            }
            if self.plan.current == Quality::Studio {
                for j in 0..10 {
                    self.block(
                        "lit meter",
                        [
                            x - w * 0.362 + j as f32 * w * 0.043,
                            y - h * 0.296,
                            z + 0.041,
                        ],
                        [w * 0.034, h * 0.041, 0.005],
                        if j > 7 { GOLD } else { CYAN },
                    )?;
                }
            }
        }
        self.panel("bezel", [x, y, z], [w, h, 0.06], INK)?;
        self.block(
            "display",
            [x, y, z + 0.032],
            [w * 0.93, h * 0.88, 0.014],
            "#153F52",
        )?;
        for i in 0..6 {
            let len = w * [0.46, 0.28, 0.36, 0.15, 0.22, 0.32][i];
            self.block(
                "lit readout",
                [
                    x - w * 0.39 + len * 0.5,
                    y + h * (0.31 - i as f32 * 0.084),
                    z + 0.041,
                ],
                [len, h * 0.023, 0.004],
                if i == 1 { GOLD } else { CYAN },
            )?;
        }
        for i in 0..8 {
            let height = h * (0.13 + 0.24 * (i as f32 * 0.65).sin().abs());
            self.block(
                "lit trace",
                [
                    x + w * (0.12 + i as f32 * 0.037),
                    y - h * 0.25 + height * 0.5,
                    z + 0.041,
                ],
                [w * 0.021, height, 0.004],
                CYAN,
            )?;
        }
        Ok(())
    }
    pub(super) fn instrument(&mut self, has: &impl Fn(&str) -> bool, c: &str) -> BleshyResult<()> {
        let deep = has("retro television tv console oscilloscope arcade radar terminal");
        if !deep {
            self.panel("base", [0., 0.025, 0.], [0.58, 0.05, 0.36], STEEL)?;
            self.panel("neck", [0., 0.28, -0.055], [0.13, 0.51, 0.08], STEEL)?;
            self.panel("housing", [0., 0.61, 0.], [1.45, 0.84, 0.105], c)?;
            self.screen([0., 0.615, 0.06], 1.42, 0.79)?;
            return self.block(
                "lit status",
                [0.61, 0.205, 0.057],
                [0.043, 0.006, 0.008],
                CYAN,
            );
        }
        for x in [-0.54, 0.54] {
            self.panel("grip", [x, 0.045, 0.], [0.13, 0.09, 0.43], INK)?;
        }
        self.panel("housing", [0., 0.525, 0.], [1.45, 0.94, 0.66], c)?;
        self.panel("gasket", [0., 0.525, 0.321], [1.37, 0.86, 0.054], DARK)?;
        self.screen([-0.157, 0.524, 0.35], 0.995, 0.79)?;
        self.panel(
            "frame",
            [0.512, 0.53, 0.35],
            [0.29, 0.79, 0.04],
            if c == WOOD { GOLD } else { STEEL },
        )?;
        for y in [0.79, 0.59] {
            self.dial([0.512, y, 0.38], 0.088)?;
        }
        self.vent([0.512, 0.315, 0.38], 0.235, 7)?;
        if has("retro tv television") {
            for x in [-0.48, 0.48] {
                self.span("antenna", [0., 0.98, -0.16], [x, 1.42, -0.18], 0.012, STEEL)?;
            }
        }
        Ok(())
    }
    pub(super) fn machine(&mut self, has: &impl Fn(&str) -> bool, c: &str) -> BleshyResult<()> {
        let mobile = has("rover drone sentry turret robot");
        let cell = has("cell reactor battery");
        let case = has("crate chest toolbox case supply");
        if cell {
            self.taper("tank", [0., 0.7, 0.], 0.4, 0.4, 1.16, INK)?;
            for y in [0.1, 1.3] {
                self.taper("armor", [0., y, 0.], 0.47, 0.47, 0.2, c)?;
                self.taper(
                    "lit band",
                    [0., 0.7 + (y - 0.7) * 0.78, 0.],
                    0.414,
                    0.414,
                    0.055,
                    CYAN,
                )?;
            }
            for i in 0..10 {
                let a = i as f32 * TAU / 10.;
                self.span(
                    "lit conduit",
                    [0.398 * a.cos(), 0.27, 0.398 * a.sin()],
                    [0.398 * a.cos(), 1.13, 0.398 * a.sin()],
                    0.033,
                    CYAN,
                )?;
            }
            return self.taper("terminal", [0., 1.43, 0.], 0.24, 0.19, 0.06, STEEL);
        }
        let y = if mobile { 0.49 } else { 0.37 };
        self.panel("housing", [0., y, 0.], [1.5, 0.67, 0.84], c)?;
        self.panel("gasket", [0., y + 0.273, 0.], [1.512, 0.028, 0.85], INK)?;
        for x in [-0.61, 0.61] {
            self.panel("brace", [x, y, 0.], [0.125, 0.74, 0.91], INK)?;
            for dy in [-0.25, 0.25] {
                self.disc("bolt", [x, y + dy, 0.46], 0.029, 0.018, STEEL)?;
            }
            if case {
                self.panel("latch", [x, y + 0.18, 0.47], [0.155, 0.19, 0.04], STEEL)?;
            }
        }
        if case {
            self.panel("inset", [0., y, 0.42], [0.93, 0.37, 0.027], DARK)?;
            return self.handle(y + 0.37);
        }
        self.vent([-0.265, y, 0.426], 0.41, 10)?;
        self.screen([0.241, y + 0.071, 0.433], 0.441, 0.277)?;
        for x in [0.1, 0.24, 0.38] {
            self.dial([x, y - 0.157, 0.45], 0.054)?;
        }
        if mobile {
            for x in [-0.56, 0., 0.56] {
                for z in [-0.53, 0.53] {
                    self.disc("tire", [x, 0.245, z], 0.245, 0.19, INK)?;
                    self.disc("hub", [x, 0.245, z], 0.145, 0.21, STEEL)?;
                    self.disc("axle", [x, 0.245, z], 0.073, 0.22, c)?;
                }
            }
            self.taper("pivot", [0., 0.95, 0.], 0.19, 0.115, 0.26, STEEL)?;
            self.panel("sensor", [0., 1.17, 0.], [0.72, 0.32, 0.365], INK)?;
            for x in [-0.18, 0.18] {
                self.ring("rim", [x, 1.17, 0.193], 0.096, 0.017, STEEL)?;
                self.disc("lit optic", [x, 1.17, 0.193], 0.082, 0.025, CYAN)?;
            }
        } else {
            for x in [-0.36, 0.36] {
                self.taper("tank", [x, 0.93, 0.], 0.21, 0.21, 0.46, STEEL)?;
                for i in 0..5 {
                    self.taper(
                        "fin",
                        [x, 0.84 + i as f32 * 0.066, 0.],
                        0.244,
                        0.244,
                        0.028,
                        INK,
                    )?;
                }
            }
            self.handle(1.16)?;
            for x in [-0.61, 0.61] {
                self.span("support", [x, 0.72, 0.], [x, 1.17, 0.], 0.04, STEEL)?;
            }
        }
        Ok(())
    }
    fn handle(&mut self, y: f32) -> BleshyResult<()> {
        for x in [-0.61, 0.61] {
            self.span("joint", [x, y, 0.], [x * 0.76, y + 0.15, 0.], 0.037, STEEL)?;
        }
        self.span(
            "grip",
            [-0.47, y + 0.15, 0.],
            [0.47, y + 0.15, 0.],
            0.051,
            INK,
        )
    }
    pub(super) fn opening(&mut self, door: bool, arch: bool, c: &str) -> BleshyResult<()> {
        let h = if door { 2.15 } else { 1.4 };
        for x in [-0.65, 0.65] {
            self.panel("jamb", [x, h * 0.5, 0.], [0.1, h, 0.19], c)?;
        }
        for y in [0., h] {
            self.panel("sill", [0., y, 0.], [1.44, 0.1, 0.235], c)?;
        }
        if arch {
            for i in 0..16 {
                let point = |k: usize| {
                    let a = k as f32 * TAU / 32.;
                    [0.65 * a.cos(), h + 0.65 * a.sin(), 0.]
                };
                self.span("arch", point(i), point(i + 1), 0.062, c)?;
                if i % 2 == 1 {
                    self.span("spoke", [0., h, 0.], point(i), 0.019, c)?;
                }
            }
        }
        if door {
            self.panel("leaf", [0., h * 0.5, 0.], [1.188, h - 0.103, 0.075], c)?;
            for x in [-0.28, 0.28] {
                for y in [0.53, 1.57] {
                    self.panel("reveal", [x, y, 0.041], [0.5, 0.85, 0.025], DARK)?;
                    self.panel("panel", [x, y, 0.059], [0.458, 0.803, 0.045], c)?;
                }
            }
            for y in [0.24, 1.04, 1.93] {
                self.taper("hinge", [-0.59, y, 0.074], 0.024, 0.024, 0.14, GOLD)?;
            }
            self.dial([0.495, 1.05, 0.05], 0.069)?;
            self.span("lever", [0.5, 1.05, 0.11], [0.31, 1.05, 0.11], 0.021, GOLD)
        } else {
            self.block(
                "glass",
                [0., h * 0.5, -0.046],
                [1.2, h - 0.1, 0.021],
                "#8CB6CF",
            )?;
            self.block("mullion", [0., h * 0.5, 0.], [0.049, h, 0.08], c)?;
            self.block("rail", [0., h * 0.5, 0.], [1.21, 0.049, 0.08], c)
        }
    }
    pub(super) fn storage(&mut self, c: &str, n: usize) -> BleshyResult<()> {
        let h = n as f32 * 0.27;
        self.panel("plinth", [0., 0.05, 0.], [0.75, 0.1, 0.51], INK)?;
        self.panel("carcass", [0., 0.1 + h * 0.5, 0.], [0.86, h, 0.58], c)?;
        self.panel("top", [0., 0.13 + h, 0.], [0.9, 0.06, 0.62], c)?;
        for i in 0..n {
            let y = 0.235 + 0.27 * i as f32;
            self.panel("drawer", [0., y, 0.302], [0.807, 0.247, 0.053], c)?;
            for x in [-0.12, 0.12] {
                self.disc("post", [x, y, 0.35], 0.018, 0.054, GOLD)?;
            }
            self.span("pull", [-0.14, y, 0.38], [0.14, y, 0.38], 0.017, GOLD)?;
        }
        Ok(())
    }
    pub(super) fn bed(&mut self, c: &str) -> BleshyResult<()> {
        self.panel("plinth", [0., 0.14, 0.], [1.86, 0.28, 2.36], WOOD)?;
        self.panel("headboard", [0., 0.57, -1.17], [1.93, 1.14, 0.12], WOOD)?;
        self.panel("mattress", [0., 0.39, 0.], [1.82, 0.25, 2.21], WHITE)?;
        self.panel("duvet", [0., 0.49, 0.336], [1.916, 0.21, 1.61], c)?;
        for z in [0.82, 0.904] {
            self.block("stripe", [0., 0.599, z], [1.91, 0.011, 0.044], PALE)?;
        }
        for x in [-0.432, 0.432] {
            self.oval("pillow", [x, 0.568, -0.774], [0.419, 0.141, 0.298], WHITE)?;
        }
        Ok(())
    }
    pub(super) fn compose(&mut self, has: &impl Fn(&str) -> bool) -> BleshyResult<()> {
        let night = has("night rainy evening cyberpunk midnight");
        let wild = has("forest campsite river camp landscape");
        let urban = has("street alley plaza marketplace market village");
        self.scene.apply_lighting_preset(
            if night || (self.plan.purpose == Purpose::Cinema && !has("day daylight sunny")) {
                Light::DramaticCinematic
            } else if wild || urban {
                Light::OutdoorDaylight
            } else {
                Light::StudioProduct
            },
        );
        if wild {
            return self.grove();
        }
        if urban {
            return self.street(has("market marketplace village medieval"));
        }
        let lab = has("research station laboratory space cockpit europa spaceship arctic");
        let shop = has("industrial garage warehouse workshop repair");
        let sleep = has("bedroom apartment dormitory cabin bed");
        let wall = if lab {
            STEEL
        } else if shop {
            "#626B66"
        } else {
            "#C7D0BF"
        };
        let frame = if lab || shop { INK } else { WOOD };
        let accent = if lab {
            CYAN
        } else if shop {
            "#E59A36"
        } else {
            "#326E73"
        };
        self.group("architecture", [0.; 3], 0., 1., |g| {
            g.block("foundation", [0., -0.165, 0.], [7.2, 0.25, 5.8], INK)?;
            for i in 0..16 {
                g.block(
                    "plank",
                    [0., -0.04, -2.625 + i as f32 * 0.35],
                    [7., 0.08, 0.345],
                    if lab || shop { STEEL } else { "#C38E60" },
                )?;
            }
            g.block("wall", [-3.5, 1.54, 0.], [0.14, 3.08, 5.6], wall)?;
            for (x, w) in [(-1.8, 3.4), (2.9, 1.2)] {
                g.block("wall", [x, 1.54, -2.8], [w, 3.08, 0.14], wall)?;
            }
            for (y, h) in [(0.55, 1.1), (2.94, 0.28)] {
                g.block("wall", [1.1, y, -2.8], [2.4, h, 0.14], wall)?;
            }
            g.block("beam", [0., 3.08, -2.8], [7.15, 0.13, 0.21], frame)?;
            g.block("beam", [-3.5, 3.08, 0.], [0.21, 0.13, 5.66], frame)?;
            g.block("trim", [0., 0.095, -2.686], [7., 0.19, 0.09], frame)?;
            g.block("trim", [-3.39, 0.095, 0.], [0.08, 0.19, 5.6], frame)?;
            g.group("window", [1.1, 1.1, -2.79], 0., 1., |g| {
                g.block(
                    "lit sky",
                    [0., 0.85, -0.08],
                    [2.4, 1.7, 0.035],
                    if night { "#334776" } else { "#A4CFDA" },
                )?;
                for x in [-1.2, -0.4, 0.4, 1.2] {
                    g.block("mullion", [x, 0.85, 0.], [0.06, 1.7, 0.16], frame)?;
                }
                for y in [0., 1.16, 1.7] {
                    g.block("sill", [0., y, 0.], [2.49, 0.07, 0.23], frame)?;
                }
                Ok(())
            })?;
            g.group("entry", [-3.4, 0., 1.71], TAU * 0.25, 1., |g| {
                g.opening(true, false, frame)
            })
        })?;
        self.shell_extensions(has, frame, wall)?;
        self.group("study", [1.36, 0., -1.8], 0., 1., |g| {
            g.group("desk", [0.; 3], 0., 1., |g| {
                g.casework(false, false, frame)?;
                g.group("equipment", [0., 0.89, -0.13], 0., 0.66, |g| {
                    if shop {
                        g.equipment(
                            "oscilloscope",
                            &|s| s.split_whitespace().any(|v| v == "oscilloscope"),
                            accent,
                        )
                    } else {
                        g.instrument(&|_| false, INK)
                    }
                })?;
                g.block("keyboard", [0., 0.912, 0.25], [0.58, 0.044, 0.19], INK)?;
                for i in 0..3 {
                    g.block(
                        "keys",
                        [0., 0.938, 0.19 + i as f32 * 0.055],
                        [0.51, 0.01, 0.036],
                        STEEL,
                    )?;
                }
                g.group("lamp", [0.61, 0.89, -0.21], 0., 0.34, |g| {
                    g.luminaire(false, accent)
                })
            })?;
            g.group("chair", [0.11, 0., 1.02], TAU * 0.46, 1., |g| {
                g.seating(1, true, true, accent)
            })
        })?;
        self.group("storage", [2.95, 0., -2.19], 0., 0.93, |g| {
            g.storage(frame, 5)
        })?;
        self.group("feature", [-1.82, 0., -1.35], 0., 1., |g| {
            if sleep {
                g.bed(accent)?;
                g.group("nightstand", [1.43, 0., -0.79], 0., 0.88, |g| {
                    g.storage(frame, 2)?;
                    g.group("light", [0., 0.7, 0.], 0., 0.47, |g| {
                        g.luminaire(false, PALE)
                    })
                })?;
            } else if has("warehouse hangar") {
                for i in 0..2 {
                    for j in 0..(2 - i) {
                        g.group(
                            &format!("load-{i}-{j}"),
                            [0.11 + i as f32 * 1.01, j as f32 * 0.75, -0.5],
                            0.,
                            0.92,
                            |g| g.machine(&|s| s.contains("crate"), accent),
                        )?;
                    }
                }
            } else if lab || shop {
                g.casework(false, false, STEEL)?;
                g.group("module", [0., 0.89, 0.], 0., 0.86, |g| {
                    if lab {
                        g.equipment(
                            "terminal",
                            &|s| s.split_whitespace().any(|v| v == "terminal"),
                            WHITE,
                        )
                    } else {
                        g.machine(&|_| false, accent)
                    }
                })?;
                for x in [-1.09, 1.09] {
                    g.group(
                        if x < 0. { "left" } else { "right" },
                        [x, 0., -0.61],
                        0.,
                        0.78,
                        |g| g.machine(&|s| s.contains("cell"), accent),
                    )?;
                }
                for i in 0..5 {
                    g.block(
                        "lit bar",
                        [0., 2.12 + i as f32 * 0.128, -1.32],
                        [2.53, 0.037, 0.09],
                        accent,
                    )?;
                }
            } else {
                g.casework(true, false, frame)?;
            }
            Ok(())
        })?;
        if lab || shop {
            for i in 0..8 {
                self.block(
                    "marking",
                    [-2.76 + i as f32 * 0.79, 0.007, 0.13],
                    [0.51, 0.014, 0.075],
                    accent,
                )?;
            }
            self.group("freight", [-2.32, 0., 0.49], 0., 0.73, |g| {
                g.machine(&|s| s.contains("crate"), accent)
            })?;
        } else {
            self.block("rug", [0.32, 0.012, 1.14], [3.88, 0.024, 2.01], accent)?;
            for z in [0.284, 1.993] {
                self.block("stripe", [0.32, 0.028, z], [3.74, 0.009, 0.051], PALE)?;
            }
            if !sleep {
                self.group("lounge", [-1.85, 0., 0.795], TAU * 0.23, 1., |g| {
                    g.seating(2, true, true, accent)
                })?;
                self.group("coffee", [0., 0.024, 1.071], 0., 0.57, |g| {
                    g.casework(false, true, frame)
                })?;
            }
        }
        if lab || shop {
            return self.group("service cart", [2.67, 0., 1.74], -0.34, 0.75, |g| {
                for x in [-0.48, 0.48] {
                    for z in [-0.29, 0.29] {
                        g.disc("tire", [x, 0.106, z], 0.106, 0.087, INK)?;
                        g.span("rail", [x, 0.11, z], [x, 1.04, z], 0.028, STEEL)?;
                    }
                }
                for y in [0.25, 0.92] {
                    g.block("tray", [0., y, 0.], [1.07, 0.087, 0.705], accent)?;
                }
                g.group("toolbox", [0., 0.965, 0.], 0., 0.54, |g| {
                    g.machine(&|s| s.contains("crate"), WHITE)
                })
            });
        }
        self.group("planter", [2.82, 0., 1.77], 0., 1., |g| {
            g.taper("vase", [0., 0.26, 0.], 0.212, 0.321, 0.52, WHITE)?;
            for i in 0..g.density * 4 {
                let a = i as f32 * 2.4 + g.seed as f32;
                let end = [0.33 * a.sin(), 1.17 + 0.32 * a.cos(), 0.32 * a.cos()];
                g.span("stem", [0., 0.42, 0.], end, 0.013, "#327248")?;
                g.oval(
                    "leaf",
                    end,
                    [0.122, 0.246, 0.119],
                    if i % 2 == 0 { "#4A875A" } else { "#7CA64D" },
                )?;
            }
            Ok(())
        })
    }
    fn street(&mut self, market: bool) -> BleshyResult<()> {
        self.block(
            "road",
            [0., -0.13, 0.],
            [10., 0.26, 7.],
            if market { "#B69A73" } else { "#293849" },
        )?;
        for i in 0..3 {
            let x = (i as f32 - 1.) * 3.22;
            let color = if market {
                [RED, BLUE, "#477351"][i]
            } else {
                [PINK, CYAN, GOLD][i]
            };
            self.group(&format!("shop-{i}"), [x, 0., -1.58], 0., 1., |g| {
                let h = if market { 3.4 } else { [5.2, 4.36, 6.12][i] };
                g.block("pavement", [0., 0.08, 0.64], [3.21, 0.16, 4.64], STEEL)?;
                g.block(
                    "wall",
                    [0., h * 0.5 + 0.16, -0.62],
                    [3.18, h, 2.28],
                    if market { "#D5AF76" } else { "#394458" },
                )?;
                for x in [-1.47, 0., 1.47] {
                    g.block(
                        "timber",
                        [x, h * 0.5 + 0.16, 0.54],
                        [0.12, h, 0.15],
                        if market { WOOD } else { INK },
                    )?;
                }
                for j in 0..if market { 1 } else { 3 } {
                    let y = h - 0.36 - j as f32 * 0.754;
                    for k in 0..6 {
                        g.block(
                            "lit pane",
                            [-1.15 + k as f32 * 0.46, y, 0.53],
                            [0.32, 0.48, 0.045],
                            if (k + j + i) % 3 == 0 {
                                color
                            } else {
                                "#314055"
                            },
                        )?;
                    }
                }
                g.block("cornice", [0., h + 0.18, -0.62], [3.21, 0.17, 2.52], DARK)?;
                if market {
                    for x in [-1.32, 1.32] {
                        g.span("pillar", [x, 0.16, 2.45], [x, 2.28, 2.45], 0.058, WOOD)?;
                    }
                    for k in 0..10 {
                        let x = -1.35 + k as f32 * 0.3;
                        let c = if k % 2 == 0 { PALE } else { color };
                        g.part(
                            "awning",
                            P::Box {
                                width: 0.302,
                                height: 0.075,
                                depth: 2.18,
                            },
                            [x, 2.49, 1.54],
                            Quat::from_rotation_x(0.234),
                            c,
                        )?;
                        g.block("valance", [x, 2.128, 2.58], [0.302, 0.24, 0.066], c)?;
                    }
                    g.panel("timber", [0., 0.598, 2.13], [2.43, 0.876, 0.638], WOOD)?;
                    for j in 0..3 {
                        for k in 0..g.density * 2 {
                            g.oval(
                                "produce",
                                [
                                    (j as f32 - 1.) * 0.75 + (k % 3) as f32 * 0.19 - 0.19,
                                    1.145,
                                    1.94 + (k / 3) as f32 * 0.19,
                                ],
                                [0.103; 3],
                                [RED, GOLD, "#80A753"][j],
                            )?;
                        }
                    }
                } else {
                    g.block("display", [0., 1.19, 0.58], [2.84, 1.98, 0.084], INK)?;
                    for x in [-1.21, -0.71, 0.71, 1.21] {
                        g.block("lit panel", [x, 1.28, 0.635], [0.39, 1.58, 0.042], color)?;
                    }
                    g.block("canopy", [0., 2.29, 1.03], [3.22 - 0.08, 0.18, 1.12], INK)?;
                    g.block(
                        "lit trim",
                        [0., 2.29, 1.61],
                        [3.22 - 0.08, 0.066, 0.06],
                        color,
                    )?;
                    g.block("sign", [1.23, 3.16, 1.19], [0.59, 1.54, 0.19], INK)?;
                    g.span(
                        "bracket",
                        [1.23, 3.73, 0.5],
                        [1.23, 3.73, 1.19],
                        0.049,
                        STEEL,
                    )?;
                    for j in 0..3 {
                        g.ring(
                            "lit logo",
                            [1.23, 2.73 + j as f32 * 0.43, 1.3],
                            0.154,
                            0.038,
                            color,
                        )?;
                    }
                    g.block("marking", [0., 0.012, 3.97], [1.72, 0.022, 0.106], PALE)?;
                }
                Ok(())
            })?;
        }
        for (i, x) in [-4.44, -1.61, 1.61, 4.44].into_iter().enumerate() {
            self.group(&format!("streetlight-{i}"), [x, 0.16, 1.12], 0., 1., |g| {
                g.taper("base", [0., 0.18, 0.], 0.14, 0.093, 0.36, INK)?;
                g.taper(
                    "post",
                    [0., 1.22, 0.],
                    0.076,
                    0.056,
                    2.44,
                    if market { WOOD } else { STEEL },
                )?;
                if market {
                    g.taper("lit lantern", [0., 2.53, 0.], 0.129, 0.19, 0.35, GOLD)?;
                    g.taper("cap", [0., 2.8, 0.], 0.28, 0.014, 0.19, INK)?;
                } else {
                    g.span("brace", [0., 2.35, 0.], [0., 2.68, 0.68], 0.056, STEEL)?;
                    g.panel("housing", [0., 2.68, 0.76], [0.3, 0.11, 0.52], INK)?;
                    g.panel("lit panel", [0., 2.61, 0.76], [0.26, 0.05, 0.47], CYAN)?;
                }
                Ok(())
            })?;
        }
        if market {
            for (i, x) in [-3.84, -3.1, 3.86].into_iter().enumerate() {
                self.group(&format!("barrel-{i}"), [x, 0., 2.03], 0., 1., |g| {
                    g.taper("timber", [0., 0.23, 0.], 0.296, 0.354, 0.46, WOOD)?;
                    g.taper("timber", [0., 0.676, 0.], 0.354, 0.296, 0.432, WOOD)?;
                    for y in [0.14, 0.45, 0.758] {
                        let r = if y == 0.45 { 0.37 } else { 0.33 };
                        g.taper("hoop", [0., y, 0.], r, r, 0.062, INK)?;
                    }
                    Ok(())
                })?;
            }
        } else {
            for i in 0..7 {
                self.block(
                    "crossing",
                    [-3.02, 0.006, 1.52 + i as f32 * 0.29],
                    [1.28, 0.012, 0.172],
                    WHITE,
                )?;
            }
        }
        Ok(())
    }
    fn grove(&mut self) -> BleshyResult<()> {
        self.block("soil", [-1., -0.221, 0.], [7., 0.44, 7.], "#63784A")?;
        self.block("river", [3.5, -0.22, 0.], [2., 0.268, 7.], "#367F95")?;
        let mut state = self.seed;
        let mut rand = || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 8) as f32 / 16777216.
        };
        for i in 0..self.density * 5 {
            let x = if i % 2 == 0 {
                -3.92 + rand() * 0.76
            } else {
                -2.9 + rand() * 4.81
            };
            let z = if i % 2 == 0 {
                -2.99 + rand() * 5.83
            } else {
                -3.07 + rand() * 0.52
            };
            self.group(
                &format!("pine-{i}"),
                [x, 0., z],
                0.,
                0.63 + 0.62 * rand(),
                |g| {
                    g.taper("trunk", [0., 0.62, 0.], 0.139, 0.08, 1.24, WOOD)?;
                    for j in 0..3 {
                        g.taper(
                            "needles",
                            [0., 1.26 + 0.61 * j as f32, 0.],
                            0.84 - 0.142 * j as f32,
                            0.01,
                            1.57,
                            ["#20483C", "#32604B", "#53815B"][j],
                        )?;
                    }
                    Ok(())
                },
            )?;
        }
        // Bank reeds and broken highlights follow the same shoreline.
        for i in 0..self.density * 9 {
            let z = 6.6 * rand() - 3.3;
            let x = 2.09 - rand() * 0.28;
            for j in [-1., 0., 1.] {
                self.span(
                    "rush",
                    [x, 0., z],
                    [x + j * 0.064, 0.16 + rand() * 0.21, z + 0.043],
                    0.021,
                    "#B8B353",
                )?;
            }
            self.block(
                "ripple",
                [2.98 + rand() * 1.21, -0.084, z],
                [0.041, 0.008, 0.31],
                if i % 3 == 0 { "#82C9C5" } else { "#549EA9" },
            )?;
        }
        for i in 0..24 {
            self.oval(
                "stone",
                [2.41 + 0.22 * rand(), 0., -3.35 + 0.29 * i as f32],
                [0.21, [0.08, 0.23, 0.14][i % 3], 0.22],
                STEEL,
            )?;
        }
        self.group("shelter", [-1.24, 0., -0.936], 0.27, 1., |g| {
            for s in [-1., 1.] {
                g.part(
                    "canvas",
                    P::Box {
                        width: 0.052,
                        height: 2.021,
                        depth: 2.26,
                    },
                    [s * 0.58, 0.82, 0.],
                    Quat::from_rotation_z(s * 0.615),
                    "#DA782D",
                )?;
                for z in [-1.132, 1.132] {
                    g.span("pole", [s * 1.16, 0., z], [0., 1.66, z], 0.037, PALE)?;
                }
            }
            g.block("groundsheet", [0., 0.03, 0.], [2.22, 0.06, 2.19], INK)?;
            g.panel("duvet", [0., 0.122, 0.], [0.84, 0.132, 1.92], RED)
        })?;
        self.group("hearth", [0.53, 0., 1.23], 0., 1., |g| {
            for i in 0..11 {
                let a = i as f32 * TAU / 11.;
                g.oval(
                    "stone",
                    [0.52 * a.cos(), 0.074, 0.52 * a.sin()],
                    [0.16, 0.139, 0.16],
                    STEEL,
                )?;
            }
            for x in [-0.175, 0., 0.175] {
                g.taper(
                    "lit flame",
                    [x, 0.31, 0.],
                    0.195,
                    0.01,
                    if x == 0. { 0.75 } else { 0.5 },
                    if x == 0. { GOLD } else { RED },
                )?;
            }
            g.span(
                "timber",
                [-2.27, 0.215, 1.01],
                [-0.42, 0.215, 1.01],
                0.215,
                WOOD,
            )
        })
    }
}
pub(crate) fn refine(
    scene: &mut Scene,
    root: ObjectId,
    intent: &str,
    b: &ResourceBudgets,
) -> BleshyResult<serde_json::Value> {
    let o = scene
        .objects
        .get(&root)
        .ok_or_else(|| invalid("unknown root"))?;
    if o.metadata.get("family").map(String::as_str) != Some("environment") {
        return Err(invalid("select an environment"));
    }
    let q = intent.to_lowercase();
    let mut stack = o.children.clone();
    let mut ids = Vec::new();
    while let Some(id) = stack.pop() {
        stack.extend(&scene.objects[&id].children);
        ids.push(id);
        if ids.len() > scene.objects.len() {
            return Err(invalid("cyclic scene"));
        }
    }
    if regions::protected(scene, root) {
        return Err(invalid("environment is locked"));
    }
    if let Some(item) = q.strip_prefix("add ")
        && !q.contains("clutter")
    {
        return regions::add(scene, root, &ids, item, b);
    }
    let mut changed = 0;
    if q.contains("night") || q.contains("day") {
        scene.apply_lighting_preset(if q.contains("night") {
            Light::DramaticCinematic
        } else {
            Light::OutdoorDaylight
        });
        changed = 1;
    } else if q.contains("clutter") {
        let desk = ids
            .iter()
            .copied()
            .find(|id| {
                scene.objects[id]
                    .metadata
                    .get("region")
                    .is_some_and(|v| v == "desk")
            })
            .ok_or_else(|| invalid("no work surface"))?;
        if regions::protected(scene, desk) {
            return Err(invalid("desk is locked"));
        }
        let path = scene.objects[&desk].name.clone();
        if scene.objects[&desk].children.iter().any(|id| {
            scene.objects[id]
                .metadata
                .get("region")
                .is_some_and(|v| v == "supplies")
        }) {
            return Err(invalid("work surface already furnished"));
        }
        let plan = Plan::new(scene, &Request::default());
        let mut g = Builder {
            plan,
            scene,
            b,
            root: desk,
            limit: b.max_triangles,
            count: 0,
            total: 0,
            path,
            cache: BTreeMap::new(),
            textures: BTreeMap::new(),
            seed: 42,
            density: 1,
            compact: true,
            aged: false,
            labels: BTreeMap::new(),
            mats: BTreeMap::new(),
        };
        g.group("supplies", [-0.59, 0.89, 0.272], 0., 1., |g| {
            for i in 0..3 {
                g.block(
                    "notebook",
                    [i as f32 * 0.016, 0.0175 + i as f32 * 0.035, 0.],
                    [0.26, 0.035, 0.224],
                    [RED, PALE, BLUE][i],
                )?;
            }
            g.taper("vase", [1.148, 0.09, 0.], 0.074, 0.079, 0.18, STEEL)?;
            for i in 0..4 {
                g.span(
                    "pencil",
                    [1.148, 0.07, 0.],
                    [1.064 + 0.052 * i as f32, 0.284, 0.032],
                    0.009,
                    GOLD,
                )?;
            }
            Ok(())
        })?;
        changed = g.count;
    } else if q.contains("metal") {
        let mat = scene
            .materials
            .insert_definition(build_preset_material(Kind::BrushedSteel));
        for id in ids {
            if !regions::protected(scene, id)
                && scene.objects[&id]
                    .material_overrides
                    .get(&0)
                    .is_some_and(|mid| {
                        scene
                            .materials
                            .definitions
                            .get(mid)
                            .and_then(|m| m.preset_source.as_deref())
                            == Some(if q.contains("plastic") {
                                "Plastic"
                            } else {
                                "Wood"
                            })
                    })
            {
                scene.assign_material(id, 0, mat)?;
                changed += 1;
            }
        }
    } else {
        let spacious = q.contains("spacious");
        let desk = q.contains("desk") && q.contains("window");
        for &id in &ids {
            let o = &scene.objects[&id];
            let mut t = o.local_transform;
            match o.metadata.get("region").map(String::as_str) {
                Some("chair") if q.contains("chair") && q.contains("window") => {
                    t.translation.z = 0.89;
                    t.translation.x = 0.;
                }
                Some("desk") if q.contains("larger") && q.contains("desk") => {
                    t.scale = Vec3::new(1.19, 1., 1.09)
                }
                Some("desk") if desk => {
                    t.translation.z = -0.36;
                    t.translation.x = -0.26;
                }
                Some("architecture") if spacious => t.scale *= Vec3::new(1.18, 1., 1.18),
                _ => continue,
            }
            if t != o.local_transform {
                if regions::protected(scene, id)
                    || ids.iter().any(|k| {
                        scene.objects[k].metadata.contains_key("locked")
                            && scene.objects[k].name.starts_with(&format!("{}/", o.name))
                    })
                {
                    return Err(invalid("target contains locked parts"));
                }
                scene.set_transform(id, t)?;
                changed += 1;
            }
        }
    }
    if changed == 0 {
        return Err(invalid("no applicable edit for this layout"));
    }
    Ok(serde_json::json!({"root_id":root,"changed":changed}))
}
