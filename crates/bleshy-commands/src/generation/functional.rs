//! Resolve the subject before interpreting material, setting and attachment words.
use super::*;
const SPACES: &str = "bedroom workshop street alley station marketplace market office warehouse campsite camp apartment room cockpit studio village plaza laboratory cabin showroom garage dormitory classroom loft interior suite store shop landscape hangar";
const DEVICES: &str = "monitor screen television tv terminal console computer oscilloscope radar arcade display laptop tablet amplifier receiver synthesizer panel analyzer analyser recorder meter keyboard";
const AUDIO: &str = "radio speaker stereo boombox loudspeaker";
const OBJECTS: &str = "lamp light lantern camera gateway door window shutter portal nightstand cabinet dresser cupboard bed desk bookcase bookshelf shelf table chair seat sofa stool bench crane arm car van truck compressor generator motor engine reactor battery cell crate case chest rover sentry turret drone robot pump toolbox inverter server appliance tripod fan";
pub(super) fn subject<'a>(words: &[&'a str]) -> &'a str {
    let mut result = "";
    for &word in words {
        if matches!(
            word,
            "with"
                | "containing"
                | "beside"
                | "featuring"
                | "for"
                | "on"
                | "near"
                | "inside"
                | "by"
                | "in"
                | "under"
                | "and"
        ) && !result.is_empty()
        {
            break;
        }
        if [SPACES, DEVICES, AUDIO, OBJECTS]
            .iter()
            .any(|s| s.split_whitespace().any(|w| w == word))
        {
            result = word;
        }
    }
    result
}
pub(super) fn space(word: &str) -> bool {
    SPACES.split_whitespace().any(|w| w == word)
}
pub(super) fn audio(word: &str) -> bool {
    AUDIO.split_whitespace().any(|w| w == word)
}
pub(super) fn device(word: &str) -> bool {
    DEVICES.split_whitespace().any(|w| w == word)
}
#[derive(Clone, Copy, PartialEq)]
enum Face {
    Vitals,
    Trace,
    Sound,
    Control,
    Keyboard,
    Station,
}
impl Builder<'_> {
    pub(super) fn equipment(
        &mut self,
        head: &str,
        has: &impl Fn(&str) -> bool,
        c: &str,
    ) -> BleshyResult<()> {
        let face = if has("patient medical hospital vital cardiac ecg") {
            Face::Vitals
        } else if has("oscilloscope analyzer analyser waveform signal meter") {
            Face::Trace
        } else if has("amplifier receiver audio synthesizer mixer recorder") {
            Face::Sound
        } else if head == "panel" || has("industrial plc control") {
            Face::Control
        } else if head == "keyboard" {
            Face::Keyboard
        } else if has("console terminal laptop workstation") {
            Face::Station
        } else {
            return self.instrument(has, c);
        };
        let portable = has("portable field mobile travel") || face == Face::Vitals;
        let station = face == Face::Station;
        let (w, h, d) = match face {
            Face::Vitals => (1.05, 0.81, 0.29),
            Face::Trace => (1.52, 0.75, 0.72),
            Face::Sound => (1.66, 0.39, 0.82),
            Face::Control => (1.02, 1.24, 0.38),
            Face::Station => (1.54, 0.86, 0.31),
            Face::Keyboard => return self.keybed(0., 0., 1.48),
        };
        let y = if station { 0.19 } else { 0.064 };
        let z = d * 0.5;
        let panel = if c == INK && matches!(face, Face::Vitals | Face::Trace) {
            WHITE
        } else {
            c
        };
        let mut faceplate = None;
        self.group("enclosure", [0., y, 0.], 0., 1., |g| {
            g.panel("housing", [0., h * 0.5, 0.], [w, h, d], panel)?;
            let housing = g.last_child();
            g.panel(
                "gasket",
                [0., h * 0.5, z],
                [w - 0.058, h - 0.061, 0.036],
                DARK,
            )?;
            g.panel(
                "faceplate",
                [0., h * 0.5, z + 0.022],
                [w - 0.078, h - 0.085, 0.022],
                if face == Face::Sound { STEEL } else { panel },
            )?;
            faceplate = Some(g.last_child());
            if !station {
                for x in [-w * 0.36, w * 0.36] {
                    g.panel("grip", [x, -y * 0.5, 0.], [w * 0.13, y, d * 0.7], INK)?;
                }
            }
            if portable {
                let grip_y = h + 0.146;
                let grip_radius = 0.043;
                let post_radius = 0.029;
                for x in [-w * 0.27, w * 0.27] {
                    g.span(
                        "hinge",
                        [x, h, 0.],
                        [x, grip_y - grip_radius, 0.],
                        post_radius,
                        STEEL,
                    )?;
                    g.attach(g.last_child(), housing, SurfaceSide::PosY)?;
                }
                let hinge = g.last_child();
                g.span(
                    "grip",
                    [-w * 0.27 - post_radius, grip_y, 0.],
                    [w * 0.27 + post_radius, grip_y, 0.],
                    grip_radius,
                    INK,
                )?;
                g.attach(g.last_child(), hinge, SurfaceSide::PosY)?;
            }
            if g.plan.current >= Quality::High {
                for x in [-1., 1.] {
                    for s in [-1., 1.] {
                        g.disc(
                            "fastener",
                            [
                                x * (w * 0.5 - 0.069),
                                h * 0.5 + s * (h * 0.5 - 0.069),
                                z + 0.035,
                            ],
                            0.013,
                            0.012,
                            STEEL,
                        )?;
                    }
                }
                g.panel("socket", [0., h * 0.28, -z], [0.21, 0.105, 0.039], INK)?;
                for x in [-0.04, 0.04] {
                    g.block(
                        "contact",
                        [x, h * 0.28, -z - 0.022],
                        [0.015, 0.045, 0.011],
                        GOLD,
                    )?;
                }
            }
            Ok(())
        })?;
        self.group("interface", [0., y, z + 0.035], 0., 1., |g| {
            match face {
                Face::Vitals | Face::Trace => {
                    // Move the entire interface with its mounting face, including controls and traces.
                    g.attach(
                        g.root,
                        faceplate.ok_or_else(|| invalid("missing faceplate"))?,
                        SurfaceSide::PosZ,
                    )?;
                    let med = face == Face::Vitals;
                    let x = if med { -0.071 } else { -0.25 };
                    let width = if med { 0.737 } else { 0.83 };
                    let height = h * 0.69;
                    g.panel("bezel", [x, h * 0.57, 0.022], [width, height, 0.048], INK)?;
                    g.block(
                        "display",
                        [x, h * 0.57, 0.050],
                        [width * 0.926, height * 0.879, 0.008],
                        "#092737",
                    )?;
                    g.wave([x, h * 0.57, 0.060], width * 0.84, height * 0.68, med)?;
                    if med {
                        for j in 0..3 {
                            g.disc(
                                "lit status",
                                [0.378, 0.61 - j as f32 * 0.115, 0.02],
                                0.029,
                                0.033,
                                [CYAN, GOLD, RED][j],
                            )?;
                        }
                        g.dial([0.378, 0.214, 0.018], 0.064)?;
                    } else {
                        for i in 0..3 {
                            for j in 0..2 {
                                g.dial(
                                    [0.284 + 0.16 * i as f32, 0.375 + 0.176 * j as f32, 0.016],
                                    0.061,
                                )?;
                            }
                        }
                    }
                    let count = if med { 3 } else { 4 };
                    for j in 0..count {
                        g.jack(
                            [
                                if med {
                                    -0.337 + j as f32 * 0.174
                                } else {
                                    0.248 + 0.124 * j as f32
                                },
                                0.135,
                                0.024,
                            ],
                            if med { "sensor" } else { "probe" },
                        )?;
                    }
                }
                Face::Sound => {
                    for x in [-0.63, 0.63] {
                        g.dial([x, 0.196, 0.016], 0.113)?;
                    }
                    for j in 0..4 {
                        let x = -0.38 + j as f32 * 0.139;
                        g.dial([x, 0.165, 0.016], 0.047)?;
                        g.block("lit level", [x, 0.271, 0.012], [0.064, 0.019, 0.014], GOLD)?;
                    }
                    for x in [0.237, 0.391] {
                        g.jack([x, 0.181, 0.02], "jack")?;
                    }
                }
                Face::Control => {
                    g.screen([0., 0.915, 0.04], 0.765, 0.396)?;
                    for i in 0..4 {
                        let x = -0.29 + 0.19 * i as f32;
                        g.disc(
                            "lit status",
                            [x, 0.609, 0.024],
                            0.035,
                            0.032,
                            if i == 0 { GOLD } else { CYAN },
                        )?;
                    }
                    g.disc("guard", [-0.211, 0.312, 0.05], 0.145, 0.069, GOLD)?;
                    g.disc("stop", [-0.211, 0.312, 0.12], 0.101, 0.105, RED)?;
                    g.vent([0.177, 0.301, 0.024], 0.328, 6)?;
                }
                Face::Station => {
                    g.screen([0., 0.45, 0.028], 1.338, 0.657)?;
                    for i in 0..5 {
                        g.block(
                            "lit status",
                            [-0.566 + i as f32 * 0.076, 0.089, 0.014],
                            [0.055, 0.017, 0.02],
                            CYAN,
                        )?;
                    }
                }
                Face::Keyboard => unreachable!(),
            }
            Ok(())
        })?;
        if station {
            self.panel("base", [0., 0.062, 0.275], [1.59, 0.124, 0.949], INK)?;
            self.span("hinge", [-0.71, 0.17, 0.], [0.71, 0.17, 0.], 0.063, STEEL)?;
            self.keybed(0.125, 0.476, 1.32)?;
        }
        if self.plan.current == Quality::Studio {
            self.group("power lead", [0., y + h * 0.28, -z], 0., 1., |g| {
                let plug_depth = 0.109;
                let connector = [0.124, 0.064, 0.067];
                g.panel("plug", [0., 0., -0.058], [0.164, 0.089, plug_depth], INK)?;
                let exit = -0.058 - plug_depth * 0.5;
                let drop = y + h * 0.28 - connector[1] * 0.5;
                let mut last = [0., 0., exit];
                for j in 1..=12 {
                    // Leave the plug along -Z and enter the grounded connector along +X.
                    let u = (j - 1) as f32 / 11.;
                    let v = j.min(11) as f32 / 11.;
                    let a = (j - 1).min(10) as f32 / 10.;
                    let pt = [u * u * 0.48, -drop * a * a * (3. - 2. * a), exit - 0.48 * v];
                    g.span("hose", last, pt, 0.014, INK)?;
                    last = pt;
                }
                last[0] += connector[0] * 0.5;
                g.panel("connector", last, connector, DARK)
            })?;
        }
        Ok(())
    }
    fn jack(&mut self, [x, y, z]: V, l: &str) -> BleshyResult<()> {
        self.disc(l, [x, y, z], 0.043, 0.05, STEEL)?;
        self.disc("bore", [x, y, z + 0.027], 0.027, 0.008, INK)?;
        if self.plan.current >= Quality::High {
            self.ring("collar", [x, y, z + 0.032], 0.034, 0.006, GOLD)?;
        }
        Ok(())
    }
    fn keybed(&mut self, y: f32, z: f32, w: f32) -> BleshyResult<()> {
        self.panel("tray", [0., y + 0.022, z], [w, 0.044, 0.427], DARK)?;
        let cols = if self.plan.current <= Quality::Lightweight {
            8
        } else {
            13
        };
        let pitch = (w - 0.084) / cols as f32;
        for row in 0..4 {
            for i in 0..cols {
                self.block(
                    "keycap",
                    [
                        (i as f32 - (cols - 1) as f32 * 0.5) * pitch,
                        y + 0.059,
                        z + row as f32 * 0.091 - 0.136,
                    ],
                    [pitch * 0.88, 0.032, 0.073],
                    if i == cols - 1 {
                        RED
                    } else if row == 0 {
                        STEEL
                    } else {
                        WHITE
                    },
                )?;
            }
        }
        Ok(())
    }
    fn wave(&mut self, [x, y, z]: V, w: f32, h: f32, medical: bool) -> BleshyResult<()> {
        let n = if self.plan.current <= Quality::Lightweight {
            24
        } else {
            48
        };
        let pt = |j: i32| {
            let u = j as f32 / n as f32;
            let f = if medical {
                [
                    0., 0.04, 0.03, 0., -0.13, 0.48, -0.29, 0.05, 0., 0.08, 0.055, 0.,
                ][(j * 24 / n % 12) as usize]
            } else {
                0.38 * (u * TAU * 2.).sin()
            };
            [x + (u - 0.5) * w, y + h * f, z]
        };
        if self.plan.current >= Quality::High {
            for i in 0..=8 {
                self.block(
                    "grid",
                    [x + w * (i as f32 / 8. - 0.5), y, z - 0.004],
                    [0.003, h, 0.002],
                    BLUE,
                )?;
            }
            for i in 0..=4 {
                self.block(
                    "grid",
                    [x, y + h * (i as f32 / 4. - 0.5), z - 0.004],
                    [w, 0.003, 0.002],
                    BLUE,
                )?;
            }
        }
        for j in 0..n {
            self.span(
                if medical { "lit pulse" } else { "lit waveform" },
                pt(j),
                pt(j + 1),
                0.006,
                if medical { "#62EDAC" } else { GOLD },
            )?;
        }
        Ok(())
    }
}
