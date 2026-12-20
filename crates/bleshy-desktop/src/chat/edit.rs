//! Provider JSON describes a single proposal. Only Studio supplies IDs and command names.
use crate::worker::Part;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum Edit {
    Finish {
        message: String,
        color: String,
        metallic: f32,
        roughness: f32,
    },
    Geometry(Geometry),
    Environment {
        message: String,
        edit: Room,
    },
}

#[derive(Deserialize)]
#[serde(tag = "edit", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Geometry {
    Resize { message: String, factor: [f64; 3] },
    Move { message: String, offset: [f64; 3] },
    Bevel { message: String },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Room {
    Day,
    Night,
    Spacious,
    DeskByWindow,
    LargerDesk,
    Clutter,
}

impl Room {
    fn intent(&self) -> &'static str {
        match self {
            Self::Day => "day lighting",
            Self::Night => "night lighting",
            Self::Spacious => "more spacious",
            Self::DeskByWindow => "move desk closer to window",
            Self::LargerDesk => "larger desk",
            Self::Clutter => "add clutter to desk",
        }
    }
}

impl Edit {
    fn valid(&self) -> bool {
        match self {
            Self::Finish {
                color,
                metallic,
                roughness,
                ..
            } => {
                color.len() == 7
                    && color.starts_with('#')
                    && color[1..].bytes().all(|b| b.is_ascii_hexdigit())
                    && (0.0..=1.0).contains(metallic)
                    && (0.0..=1.0).contains(roughness)
            }
            Self::Geometry(Geometry::Resize { factor, .. }) => {
                *factor != [1.; 3] && factor.iter().all(|x| (0.5..=2.).contains(x))
            }
            Self::Geometry(Geometry::Move { offset, .. }) => {
                *offset != [0.; 3] && offset.iter().all(|x| x.abs() <= 1.)
            }
            _ => true,
        }
    }

    fn description(&self) -> String {
        match self {
            Self::Finish {
                message,
                color,
                metallic,
                roughness,
            } => format!(
                "{message}\nSuggested {color} / metallic {metallic:.2}, roughness {roughness:.2}"
            ),
            Self::Geometry(Geometry::Resize { message, factor }) => {
                format!("{message}\nPart scale multipliers (XYZ) {factor:?}")
            }
            Self::Geometry(Geometry::Move { message, offset }) => {
                format!("{message}\nPart offset in parent coordinates (XYZ) {offset:?}")
            }
            Self::Geometry(Geometry::Bevel { message }) => {
                format!("{message}\nPart bevel, width 0.01, 2 segments")
            }
            Self::Environment { message, edit } => {
                format!("{message}\nScene change: {}", edit.intent())
            }
        }
    }

    pub fn command(&self, part: &Part, environment: Option<&str>) -> Option<Value> {
        let id = &part.id;
        Some(match self {
            Self::Finish {
                color,
                metallic,
                roughness,
                ..
            } => {
                json!({"op":"finish_part","object_id":id,"color":color,"metallic":metallic,"roughness":roughness,"opacity":1.0,"emission":0.0,"normal":null,"albedo":null})
            }
            Self::Environment { edit, .. } => {
                json!({"op":"refine_scene","root_id":environment?,"intent":edit.intent()})
            }
            Self::Geometry(Geometry::Bevel { .. }) => {
                json!({"op":"add_modifier","object_id":id,"name":"Edge finish","modifier":{"kind":"bevel","width":0.01,"segments":2}})
            }
            Self::Geometry(change) => {
                let mut t = part.transform.clone();
                for i in 0..3 {
                    match change {
                        Geometry::Resize { factor, .. } => {
                            t["scale"][i] = json!(t["scale"][i].as_f64()? * factor[i])
                        }
                        Geometry::Move { offset, .. } => {
                            t["translation"][i] = json!(t["translation"][i].as_f64()? + offset[i])
                        }
                        Geometry::Bevel { .. } => unreachable!(),
                    }
                }
                json!({"op":"transform_object","object_id":id,"transform":t})
            }
        })
    }
}

pub(super) fn parse_reply(text: &str) -> (String, Option<Edit>) {
    if let Ok(edit) = serde_json::from_str::<Edit>(text)
        && edit.valid()
    {
        return (edit.description(), Some(edit));
    }
    (text.into(), None)
}
