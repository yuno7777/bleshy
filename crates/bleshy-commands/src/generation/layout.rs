use super::*;
impl Builder<'_> {
    pub(super) fn shell_extensions(
        &mut self,
        has: &impl Fn(&str) -> bool,
        frame: &str,
        wall: &str,
    ) -> BleshyResult<()> {
        let linked = has("connected adjoining multi suite apartment");
        let enclosed = has("enclosed complete interior walkable") && !has("cutaway diorama");
        let polar = has("arctic antarctic europa frozen polar snow");
        if linked {
            self.group("passage", [3.5, 0., 0.], 0., 1., |g| {
                // 1.44 m clear passage between rooms.
                for (z, d) in [(-1.31, 2.98), (2.21, 1.18)] {
                    g.block("partition", [0., 1.54, z], [0.14, 3.08, d], wall)?;
                }
                g.block("lintel", [0., 2.68, 0.9], [0.14, 0.8, 1.44], wall)?;
                for z in [0.18, 1.62] {
                    g.block("jamb", [0., 1.14, z], [0.21, 2.28, 0.065], frame)?;
                }
                g.block("threshold", [0., 0.009, 0.9], [0.32, 0.018, 1.42], STEEL)
            })?;
            self.group("annex", [6.15, 0., 0.], 0., 1., |g| {
                g.block("foundation", [0., -0.125, 0.], [5.3, 0.25, 5.6], frame)?;
                g.block("wall", [0., 1.54, -2.8], [5.3, 3.08, 0.14], wall)?;
                g.block("beam", [0., 3.08, -2.8], [5.31, 0.13, 0.21], frame)?;
                g.group("library", [-1.37, 0., -2.11], 0., 1., |g| {
                    g.casework(true, false, frame)
                })?;
                g.group("sofa", [0.89, 0., -1.93], 0., 1.3, |g| {
                    g.seating(3, true, true, "#486373")
                })?;
                g.group("low table", [0.86, 0., -0.45], 0., 0.66, |g| {
                    g.casework(false, true, frame)
                })?;
                g.group("lighting", [2.06, 0., 1.67], TAU * 0.5, 1., |g| {
                    g.luminaire(false, PALE)
                })?;
                g.block("rug", [0.66, 0.01, 1.26], [2.62, 0.02, 1.58], "#BB7151")
            })?;
        }
        if enclosed {
            let w = if linked { 12.3 } else { 7. };
            self.group("outer shell", [-3.5 + w * 0.5, 0., 0.], 0., 1., |g| {
                g.block("wall", [w * 0.5, 1.54, 0.], [0.14, 3.08, 5.6], wall)?;
                g.block("wall", [0., 1.54, 2.8], [w, 0.14 + 2.94, 0.14], wall)?;
                g.block("ceiling", [0., 3.18, 0.], [w + 0.16, 0.16, 5.8], WHITE)?;
                for x in [-1.37, 1.37] {
                    g.block("lit strip", [x, 3.086, 0.], [0.125, 0.025, 3.64], PALE)?;
                }
                Ok(())
            })?;
            let scale = self.scene.objects[&self.root].local_transform.scale.x;
            if let Some(cam) = self.scene.cameras.get_mut(&self.scene.active_camera) {
                cam.position = Vec3::new(1.24, 1.65, 2.56) * scale;
                cam.target = Vec3::new(-0.37, 1.09, -1.83) * scale;
                cam.projection = bleshy_scene::CameraProjection::Perspective { fov_y_deg: 76. };
            }
            self.scene
                .objects
                .get_mut(&self.root)
                .unwrap()
                .metadata
                .insert("view".into(), "interior".into());
        }
        if polar {
            self.group("frost", [1.1, 1.1, -2.693], 0., 1., |g| {
                g.block(
                    "snow sill",
                    [0., 0.055, 0.056],
                    [2.38, 0.112, 0.19],
                    "#D6EFFB",
                )?;
                for j in 0..12 {
                    let h = 0.097 + 0.037 * ((j * 7) % 8) as f32;
                    g.taper(
                        "icicle",
                        [-1.077 + j as f32 * 0.195, 1.695 - h * 0.5, 0.025],
                        0.006,
                        0.058,
                        h,
                        "#CDEEFF",
                    )?;
                }
                Ok(())
            })?;
            self.group("insulation", [-3.34, 0., -1.14], 0., 1., |g| {
                for j in 0..6 {
                    let z = -1.22 + j as f32 * 0.47;
                    g.block("liner", [0., 1.52, z], [0.16, 2.85, 0.429], WHITE)?;
                    g.block("seal", [0.09, 1.68, z], [0.035, 0.21, 0.427], BLUE)?;
                }
                for y in [0.32, 2.69] {
                    g.span("pipe", [0.17, y, -1.42], [0.17, y, 1.37], 0.069, STEEL)?;
                }
                Ok(())
            })?;
        }
        if has("warehouse hangar industrial") {
            self.group("racking", [-3., 0., -1.12], TAU * 0.25, 1., |g| {
                for x in [-1.32, 1.32] {
                    for z in [-0.28, 0.28] {
                        g.block("support", [x, 1.37, z], [0.065, 2.74, 0.065], INK)?;
                    }
                }
                for j in 0..4 {
                    let y = 0.19 + 0.71 * j as f32;
                    g.block("shelf", [0., y, 0.], [2.69, 0.078, 0.611], "#E39933")?;
                    for i in 0..3 {
                        let x = -0.865 + 0.865 * i as f32;
                        g.block(
                            "carton",
                            [x, y + 0.254, 0.],
                            [0.767, 0.43, 0.542],
                            "#BF9061",
                        )?;
                        g.block("label", [x, y + 0.245, 0.274], [0.324, 0.121, 0.009], PALE)?;
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}
