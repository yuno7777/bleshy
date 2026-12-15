//! Typed procedural shader/material DAG (`MaterialGraph`) with strict port type checking,
//! cycle detection, budget enforcement, constant folding, deterministic CPU evaluation, and
//! bounded safe WGSL code generation.

use crate::coloring::{BlendMode, ColorRamp, EvaluatedSurface, SurfaceEvalContext, hash_fbm3};
use bleshy_core::{BleshyError, BleshyResult, ErrorCode, ResourceBudgets};
use bleshy_math::{LinearColor, Vec2, Vec3, hsv_to_rgb, rgb_to_hsv, smoothstep};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

/// Typed port value category enforced during graph validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortType {
    Scalar,
    Vec2,
    Vec3,
    Color,
}

/// Built-in procedural pattern primitive inside a material graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PatternKind {
    Checker,
    Stripes,
    Brick,
    Weave,
    Voronoi,
}

/// Supported node operations covering Section 51 input, math, and artistic categories.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum GraphNodeKind {
    // Input nodes
    ConstScalar {
        value: f32,
    },
    ConstColor {
        value: LinearColor,
    },
    ConstVec3 {
        value: Vec3,
    },
    Uv,
    ObjectPos,
    WorldPos,
    SurfaceNormal,
    Noise {
        frequency: f32,
        seed: u64,
    },
    // Math nodes (operate on inputs a, b, c)
    Add,
    Subtract,
    Multiply,
    Divide,
    Clamp {
        min: f32,
        max: f32,
    },
    Min,
    Max,
    Power,
    Abs,
    Smoothstep {
        edge0: f32,
        edge1: f32,
    },
    Mix,
    Remap {
        in_min: f32,
        in_max: f32,
        out_min: f32,
        out_max: f32,
    },
    // Artistic nodes
    ColorRamp {
        ramp: ColorRamp,
    },
    Gradient {
        angle_deg: f32,
    },
    Pattern {
        pattern: PatternKind,
        scale: f32,
    },
    Blend {
        mode: BlendMode,
    },
    ColorAdjust {
        hue_shift_deg: f32,
        saturation: f32,
        value: f32,
    },
    HeightToNormal {
        strength: f32,
    },
}

impl GraphNodeKind {
    #[must_use]
    pub fn output_type(&self) -> PortType {
        match self {
            Self::ConstScalar { .. }
            | Self::Noise { .. }
            | Self::Add
            | Self::Subtract
            | Self::Multiply
            | Self::Divide
            | Self::Clamp { .. }
            | Self::Min
            | Self::Max
            | Self::Power
            | Self::Abs
            | Self::Smoothstep { .. }
            | Self::Remap { .. }
            | Self::Gradient { .. }
            | Self::Pattern { .. } => PortType::Scalar,
            Self::Uv => PortType::Vec2,
            Self::ConstVec3 { .. }
            | Self::ObjectPos
            | Self::WorldPos
            | Self::SurfaceNormal
            | Self::HeightToNormal { .. } => PortType::Vec3,
            Self::ConstColor { .. }
            | Self::ColorRamp { .. }
            | Self::Blend { .. }
            | Self::ColorAdjust { .. }
            | Self::Mix => PortType::Color,
        }
    }
}

/// Node in a `MaterialGraph`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphNode {
    pub id: u32,
    pub kind: GraphNodeKind,
}

/// Directed connection from `from_node` output into `to_node` named input slot (`"a"`, `"b"`, `"t"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphEdge {
    pub from_node: u32,
    pub to_node: u32,
    pub to_slot: String,
}

/// Output channel bindings from node IDs to PBR material slots.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphOutputs {
    pub base_color: Option<u32>,
    pub metallic: Option<u32>,
    pub roughness: Option<u32>,
    pub normal: Option<u32>,
    pub emission: Option<u32>,
    pub opacity: Option<u32>,
    pub ao: Option<u32>,
}

/// Typed procedural material DAG.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MaterialGraph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub outputs: GraphOutputs,
}

#[derive(Debug, Clone, Copy)]
enum GraphVal {
    Scalar(f32),
    Vec2(Vec2),
    Vec3(Vec3),
    Color(LinearColor),
}

impl GraphVal {
    fn as_scalar(self) -> f32 {
        match self {
            Self::Scalar(v) => v,
            Self::Vec2(v) => v.x,
            Self::Vec3(v) => v.x,
            Self::Color(c) => c.luminance(),
        }
    }

    fn as_color(self) -> LinearColor {
        match self {
            Self::Color(c) => c,
            Self::Scalar(v) => LinearColor::rgb(v, v, v),
            Self::Vec2(v) => LinearColor::rgb(v.x, v.y, 0.0),
            Self::Vec3(v) => LinearColor::rgb(v.x, v.y, v.z),
        }
    }

    fn as_vec2(self) -> Vec2 {
        match self {
            Self::Vec2(v) => v,
            Self::Vec3(v) => Vec2::new(v.x, v.y),
            Self::Scalar(s) => Vec2::splat(s),
            Self::Color(c) => Vec2::new(c.r, c.g),
        }
    }

    fn as_vec3(self) -> Vec3 {
        match self {
            Self::Vec3(v) => v,
            Self::Vec2(v) => Vec3::new(v.x, v.y, 0.0),
            Self::Scalar(s) => Vec3::splat(s),
            Self::Color(c) => Vec3::new(c.r, c.g, c.b),
        }
    }
}

impl MaterialGraph {
    pub fn add_node(&mut self, kind: GraphNodeKind) -> u32 {
        let id = self.nodes.iter().map(|n| n.id + 1).max().unwrap_or(0);
        self.nodes.push(GraphNode { id, kind });
        id
    }

    pub fn connect(&mut self, from_node: u32, to_node: u32, to_slot: impl Into<String>) {
        self.edges.push(GraphEdge {
            from_node,
            to_node,
            to_slot: to_slot.into(),
        });
    }

    /// Validate node existence, cycles (Kahn topological order), and resource budgets.
    /// Returns topological execution order of node IDs.
    pub fn validate(&self, budgets: &ResourceBudgets) -> BleshyResult<Vec<u32>> {
        if self.nodes.len() > budgets.max_graph_nodes {
            budgets.check_graph_limits(self.nodes.len(), 0)?;
        }
        let mut node_map: HashMap<u32, &GraphNode> = HashMap::with_capacity(self.nodes.len());
        for n in &self.nodes {
            if node_map.insert(n.id, n).is_some() {
                return Err(BleshyError::new(
                    ErrorCode::InvalidGraph,
                    format!("duplicate node id {}", n.id),
                ));
            }
        }

        let mut indegree: HashMap<u32, usize> = self.nodes.iter().map(|n| (n.id, 0)).collect();
        let mut adj: HashMap<u32, Vec<u32>> =
            self.nodes.iter().map(|n| (n.id, Vec::new())).collect();

        for e in &self.edges {
            if !node_map.contains_key(&e.from_node) || !node_map.contains_key(&e.to_node) {
                return Err(BleshyError::new(
                    ErrorCode::InvalidGraph,
                    format!(
                        "edge ({} -> {}) references missing node",
                        e.from_node, e.to_node
                    ),
                ));
            }
            if e.from_node == e.to_node {
                return Err(BleshyError::new(
                    ErrorCode::GraphCycle,
                    format!("self-loop detected on node {}", e.from_node),
                ));
            }
            // Enforce strict port type compatibility so invalid wiring never produces broken WGSL.
            let from_ty = node_map[&e.from_node].kind.output_type();
            let to_node = node_map[&e.to_node];
            if let Some(expected) = expected_input_type(&to_node.kind, &e.to_slot)
                && from_ty != expected
            {
                return Err(BleshyError::new(
                    ErrorCode::InvalidGraph,
                    format!(
                        "port type mismatch on edge ({} -> {}.{}): expected {expected:?}, got {from_ty:?}",
                        e.from_node, e.to_node, e.to_slot
                    ),
                ));
            }
            *indegree.get_mut(&e.to_node).unwrap() += 1;
            adj.get_mut(&e.from_node).unwrap().push(e.to_node);
        }

        // Validate output bindings exist and match target channel port types.
        for (channel, out_opt, expected) in [
            ("base_color", self.outputs.base_color, PortType::Color),
            ("metallic", self.outputs.metallic, PortType::Scalar),
            ("roughness", self.outputs.roughness, PortType::Scalar),
            ("normal", self.outputs.normal, PortType::Vec3),
            ("emission", self.outputs.emission, PortType::Color),
            ("opacity", self.outputs.opacity, PortType::Scalar),
            ("ao", self.outputs.ao, PortType::Scalar),
        ] {
            if let Some(out_id) = out_opt {
                let Some(node) = node_map.get(&out_id) else {
                    return Err(BleshyError::new(
                        ErrorCode::InvalidGraph,
                        format!("graph output '{channel}' references missing node {out_id}"),
                    ));
                };
                if node.kind.output_type() != expected {
                    return Err(BleshyError::new(
                        ErrorCode::InvalidGraph,
                        format!(
                            "graph output '{channel}' expects {expected:?}, got {:?}",
                            node.kind.output_type()
                        ),
                    ));
                }
            }
        }

        // Kahn topological sort + longest path depth check
        let mut q: VecDeque<u32> = indegree
            .iter()
            .filter_map(|(&id, &deg)| (deg == 0).then_some(id))
            .collect();
        let mut depth: HashMap<u32, usize> = self.nodes.iter().map(|n| (n.id, 1)).collect();
        let mut order = Vec::with_capacity(self.nodes.len());

        while let Some(u) = q.pop_front() {
            order.push(u);
            let du = depth[&u];
            for &v in &adj[&u] {
                let dv = depth.get_mut(&v).unwrap();
                *dv = (*dv).max(du + 1);
                let deg = indegree.get_mut(&v).unwrap();
                *deg -= 1;
                if *deg == 0 {
                    q.push_back(v);
                }
            }
        }

        if order.len() != self.nodes.len() {
            return Err(
                BleshyError::new(ErrorCode::GraphCycle, "material graph contains a cycle")
                    .with_remediation("remove cyclic edge connections"),
            );
        }

        let max_depth = depth.values().copied().max().unwrap_or(0);
        budgets.check_graph_limits(self.nodes.len(), max_depth)?;
        Ok(order)
    }

    /// Fold pure constant scalar arithmetic subgraphs in place; returns number of folded nodes.
    pub fn fold_constants(&mut self) -> usize {
        let Ok(order) = self.validate(&ResourceBudgets::default()) else {
            return 0;
        };
        let mut consts: HashMap<u32, f32> = HashMap::new();
        let mut folded = 0usize;

        for id in order {
            let Some(node) = self.nodes.iter().find(|n| n.id == id).cloned() else {
                continue;
            };
            if let GraphNodeKind::ConstScalar { value } = node.kind {
                consts.insert(id, value);
                continue;
            }
            let get_c = |slot: &str| -> Option<f32> {
                self.edges
                    .iter()
                    .find(|e| e.to_node == id && e.to_slot == slot)
                    .and_then(|e| consts.get(&e.from_node).copied())
            };
            let maybe_val = match node.kind {
                GraphNodeKind::Add => get_c("a").zip(get_c("b")).map(|(a, b)| a + b),
                GraphNodeKind::Subtract => get_c("a").zip(get_c("b")).map(|(a, b)| a - b),
                GraphNodeKind::Multiply => get_c("a").zip(get_c("b")).map(|(a, b)| a * b),
                GraphNodeKind::Divide => get_c("a")
                    .zip(get_c("b"))
                    .map(|(a, b)| if b.abs() > 1e-8 { a / b } else { 0.0 }),
                GraphNodeKind::Abs => get_c("a").map(f32::abs),
                GraphNodeKind::Clamp { min, max } => get_c("a").map(|a| a.clamp(min, max)),
                _ => None,
            };
            if let Some(v) = maybe_val
                && let Some(slot) = self.nodes.iter_mut().find(|n| n.id == id)
            {
                slot.kind = GraphNodeKind::ConstScalar { value: v };
                self.edges.retain(|e| e.to_node != id);
                consts.insert(id, v);
                folded += 1;
            }
        }
        folded
    }

    /// Deterministically evaluate the validated graph on CPU for procedural texture/material baking.
    pub fn evaluate_cpu(
        &self,
        order: &[u32],
        ctx: &SurfaceEvalContext<'_>,
        mut fallback: EvaluatedSurface,
    ) -> EvaluatedSurface {
        let mut vals: HashMap<u32, GraphVal> = HashMap::with_capacity(self.nodes.len());
        let node_map: HashMap<u32, &GraphNode> = self.nodes.iter().map(|n| (n.id, n)).collect();

        for &id in order {
            let Some(node) = node_map.get(&id) else {
                continue;
            };
            let input = |slot: &str| -> Option<GraphVal> {
                self.edges
                    .iter()
                    .find(|e| e.to_node == id && e.to_slot == slot)
                    .and_then(|e| vals.get(&e.from_node).copied())
            };
            let val = match &node.kind {
                GraphNodeKind::ConstScalar { value } => GraphVal::Scalar(*value),
                GraphNodeKind::ConstColor { value } => GraphVal::Color(*value),
                GraphNodeKind::ConstVec3 { value } => GraphVal::Vec3(*value),
                GraphNodeKind::Uv => GraphVal::Vec2(ctx.uv),
                GraphNodeKind::ObjectPos => GraphVal::Vec3(ctx.object_pos),
                GraphNodeKind::WorldPos => GraphVal::Vec3(ctx.world_pos),
                GraphNodeKind::SurfaceNormal => GraphVal::Vec3(ctx.normal),
                GraphNodeKind::Noise { frequency, seed } => {
                    let p = input("pos")
                        .map(GraphVal::as_vec3)
                        .unwrap_or(ctx.object_pos);
                    GraphVal::Scalar(hash_fbm3(p * *frequency, *seed))
                }
                GraphNodeKind::Add => GraphVal::Scalar(
                    input("a").map_or(0.0, GraphVal::as_scalar)
                        + input("b").map_or(0.0, GraphVal::as_scalar),
                ),
                GraphNodeKind::Subtract => GraphVal::Scalar(
                    input("a").map_or(0.0, GraphVal::as_scalar)
                        - input("b").map_or(0.0, GraphVal::as_scalar),
                ),
                GraphNodeKind::Multiply => GraphVal::Scalar(
                    input("a").map_or(1.0, GraphVal::as_scalar)
                        * input("b").map_or(1.0, GraphVal::as_scalar),
                ),
                GraphNodeKind::Divide => {
                    let b = input("b").map_or(1.0, GraphVal::as_scalar);
                    GraphVal::Scalar(if b.abs() > 1e-8 {
                        input("a").map_or(0.0, GraphVal::as_scalar) / b
                    } else {
                        0.0
                    })
                }
                GraphNodeKind::Clamp { min, max } => GraphVal::Scalar(
                    input("a")
                        .map_or(0.0, GraphVal::as_scalar)
                        .clamp(*min, *max),
                ),
                GraphNodeKind::Min => GraphVal::Scalar(
                    input("a")
                        .map_or(0.0, GraphVal::as_scalar)
                        .min(input("b").map_or(0.0, GraphVal::as_scalar)),
                ),
                GraphNodeKind::Max => GraphVal::Scalar(
                    input("a")
                        .map_or(0.0, GraphVal::as_scalar)
                        .max(input("b").map_or(0.0, GraphVal::as_scalar)),
                ),
                GraphNodeKind::Power => GraphVal::Scalar(
                    input("a")
                        .map_or(0.0, GraphVal::as_scalar)
                        .max(0.0)
                        .powf(input("b").map_or(1.0, GraphVal::as_scalar)),
                ),
                GraphNodeKind::Abs => {
                    GraphVal::Scalar(input("a").map_or(0.0, GraphVal::as_scalar).abs())
                }
                GraphNodeKind::Smoothstep { edge0, edge1 } => GraphVal::Scalar(smoothstep(
                    *edge0,
                    *edge1,
                    input("a").map_or(0.0, GraphVal::as_scalar),
                )),
                GraphNodeKind::Mix => {
                    let a = input("a").map_or(LinearColor::BLACK, GraphVal::as_color);
                    let b = input("b").map_or(LinearColor::WHITE, GraphVal::as_color);
                    let t = input("t").map_or(0.5, GraphVal::as_scalar).clamp(0.0, 1.0);
                    GraphVal::Color(a.lerp(b, t))
                }
                GraphNodeKind::Remap {
                    in_min,
                    in_max,
                    out_min,
                    out_max,
                } => GraphVal::Scalar(bleshy_math::remap(
                    input("a").map_or(0.0, GraphVal::as_scalar),
                    *in_min,
                    *in_max,
                    *out_min,
                    *out_max,
                    true,
                )),
                GraphNodeKind::ColorRamp { ramp } => {
                    GraphVal::Color(ramp.sample(input("a").map_or(0.5, GraphVal::as_scalar)))
                }
                GraphNodeKind::Gradient { angle_deg } => {
                    let uv = input("uv").map(GraphVal::as_vec2).unwrap_or(ctx.uv);
                    let (s, c) = angle_deg.to_radians().sin_cos();
                    GraphVal::Scalar((uv.x * c + uv.y * s).clamp(0.0, 1.0))
                }
                GraphNodeKind::Pattern { pattern, scale } => {
                    let uv = input("uv").map(GraphVal::as_vec2).unwrap_or(ctx.uv) * *scale;
                    let v = eval_pattern(*pattern, uv);
                    GraphVal::Scalar(v)
                }
                GraphNodeKind::Blend { mode } => {
                    let a = input("a").map_or(LinearColor::BLACK, GraphVal::as_color);
                    let b = input("b").map_or(LinearColor::WHITE, GraphVal::as_color);
                    let t = input("t").map_or(1.0, GraphVal::as_scalar);
                    GraphVal::Color(mode.apply(a, b, t))
                }
                GraphNodeKind::ColorAdjust {
                    hue_shift_deg,
                    saturation,
                    value,
                } => {
                    let c = input("a").map_or(LinearColor::WHITE, GraphVal::as_color);
                    let (h, s, v) = rgb_to_hsv(c.r, c.g, c.b);
                    let (r, g, b) = hsv_to_rgb(
                        h + hue_shift_deg,
                        (s * saturation).clamp(0.0, 1.0),
                        (v * value).clamp(0.0, 4.0),
                    );
                    GraphVal::Color(LinearColor::new(r, g, b, c.a))
                }
                GraphNodeKind::HeightToNormal { strength } => {
                    let h = input("a").map_or(0.5, GraphVal::as_scalar);
                    let z = 1.0 / (strength.abs().max(0.01));
                    GraphVal::Vec3(Vec3::new((h - 0.5) * 2.0, 0.0, z).normalize())
                }
            };
            vals.insert(id, val);
        }

        if let Some(id) = self.outputs.base_color
            && let Some(v) = vals.get(&id)
        {
            fallback.base_color = v.as_color();
        }
        if let Some(id) = self.outputs.metallic
            && let Some(v) = vals.get(&id)
        {
            fallback.metallic = v.as_scalar().clamp(0.0, 1.0);
        }
        if let Some(id) = self.outputs.roughness
            && let Some(v) = vals.get(&id)
        {
            fallback.roughness = v.as_scalar().clamp(0.04, 1.0);
        }
        if let Some(id) = self.outputs.emission
            && let Some(v) = vals.get(&id)
        {
            fallback.emissive = v.as_color();
        }
        if let Some(id) = self.outputs.opacity
            && let Some(v) = vals.get(&id)
        {
            fallback.opacity = v.as_scalar().clamp(0.0, 1.0);
        }
        if let Some(id) = self.outputs.ao
            && let Some(v) = vals.get(&id)
        {
            fallback.ao = v.as_scalar().clamp(0.0, 1.0);
        }
        fallback
    }

    /// Generate a bounded, loop-free WGSL material evaluation module suitable for `naga` validation.
    pub fn compile_wgsl(&self, budgets: &ResourceBudgets) -> BleshyResult<String> {
        let order = self.validate(budgets)?;
        let node_map: HashMap<u32, &GraphNode> = self.nodes.iter().map(|n| (n.id, n)).collect();
        let mut src = String::from(
            "// Auto-generated bounded WGSL material graph (no loops / no untrusted raw injection)\n\
             struct GraphOut {\n\
                 base_color: vec4<f32>,\n\
                 metallic: f32,\n\
                 roughness: f32,\n\
                 ao: f32,\n\
                 opacity: f32,\n\
             };\n\
             fn graph_hash(p: vec3<f32>) -> f32 {\n\
                 return fract(sin(dot(p, vec3<f32>(12.9898, 78.233, 37.719))) * 43758.5453);\n\
             }\n\
             fn eval_material_graph(uv: vec2<f32>, obj_pos: vec3<f32>, world_pos: vec3<f32>, normal: vec3<f32>) -> GraphOut {\n",
        );

        let slot_expr = |node_id: u32, slot: &str, default_expr: &str| -> String {
            self.edges
                .iter()
                .find(|e| e.to_node == node_id && e.to_slot == slot)
                .map(|e| format!("n_{}", e.from_node))
                .unwrap_or_else(|| default_expr.to_string())
        };

        for &id in &order {
            let node = node_map[&id];
            let line = match &node.kind {
                GraphNodeKind::ConstScalar { value } => {
                    format!("    let n_{id}: f32 = {:.6};\n", value)
                }
                GraphNodeKind::ConstColor { value } => format!(
                    "    let n_{id}: vec4<f32> = vec4<f32>({:.6}, {:.6}, {:.6}, {:.6});\n",
                    value.r, value.g, value.b, value.a
                ),
                GraphNodeKind::ConstVec3 { value } => format!(
                    "    let n_{id}: vec3<f32> = vec3<f32>({:.6}, {:.6}, {:.6});\n",
                    value.x, value.y, value.z
                ),
                GraphNodeKind::Uv => format!("    let n_{id}: vec2<f32> = uv;\n"),
                GraphNodeKind::ObjectPos => format!("    let n_{id}: vec3<f32> = obj_pos;\n"),
                GraphNodeKind::WorldPos => format!("    let n_{id}: vec3<f32> = world_pos;\n"),
                GraphNodeKind::SurfaceNormal => format!("    let n_{id}: vec3<f32> = normal;\n"),
                GraphNodeKind::Noise { frequency, .. } => format!(
                    "    let n_{id}: f32 = graph_hash(floor(obj_pos * {:.6}));\n",
                    frequency
                ),
                GraphNodeKind::Add => format!(
                    "    let n_{id}: f32 = ({} + {});\n",
                    slot_expr(id, "a", "0.0"),
                    slot_expr(id, "b", "0.0")
                ),
                GraphNodeKind::Subtract => format!(
                    "    let n_{id}: f32 = ({} - {});\n",
                    slot_expr(id, "a", "0.0"),
                    slot_expr(id, "b", "0.0")
                ),
                GraphNodeKind::Multiply => format!(
                    "    let n_{id}: f32 = ({} * {});\n",
                    slot_expr(id, "a", "1.0"),
                    slot_expr(id, "b", "1.0")
                ),
                GraphNodeKind::Divide => format!(
                    "    let n_{id}: f32 = ({} / max(abs({}), 0.0001));\n",
                    slot_expr(id, "a", "0.0"),
                    slot_expr(id, "b", "1.0")
                ),
                GraphNodeKind::Clamp { min, max } => format!(
                    "    let n_{id}: f32 = clamp({}, {:.6}, {:.6});\n",
                    slot_expr(id, "a", "0.0"),
                    min,
                    max
                ),
                GraphNodeKind::Min => format!(
                    "    let n_{id}: f32 = min({}, {});\n",
                    slot_expr(id, "a", "0.0"),
                    slot_expr(id, "b", "0.0")
                ),
                GraphNodeKind::Max => format!(
                    "    let n_{id}: f32 = max({}, {});\n",
                    slot_expr(id, "a", "0.0"),
                    slot_expr(id, "b", "0.0")
                ),
                GraphNodeKind::Power => format!(
                    "    let n_{id}: f32 = pow(max({}, 0.0001), {});\n",
                    slot_expr(id, "a", "1.0"),
                    slot_expr(id, "b", "1.0")
                ),
                GraphNodeKind::Abs => {
                    format!(
                        "    let n_{id}: f32 = abs({});\n",
                        slot_expr(id, "a", "0.0")
                    )
                }
                GraphNodeKind::Smoothstep { edge0, edge1 } => format!(
                    "    let n_{id}: f32 = smoothstep({:.6}, {:.6}, {});\n",
                    edge0,
                    edge1,
                    slot_expr(id, "a", "0.5")
                ),
                GraphNodeKind::Mix => format!(
                    "    let n_{id}: vec4<f32> = mix({}, {}, clamp({}, 0.0, 1.0));\n",
                    slot_expr(id, "a", "vec4<f32>(0.0, 0.0, 0.0, 1.0)"),
                    slot_expr(id, "b", "vec4<f32>(1.0, 1.0, 1.0, 1.0)"),
                    slot_expr(id, "t", "0.5")
                ),
                GraphNodeKind::Remap {
                    in_min,
                    in_max,
                    out_min,
                    out_max,
                } => format!(
                    "    let n_{id}: f32 = mix({:.6}, {:.6}, clamp(({} - {:.6}) / max({:.6} - {:.6}, 0.0001), 0.0, 1.0));\n",
                    out_min,
                    out_max,
                    slot_expr(id, "a", "0.0"),
                    in_min,
                    in_max,
                    in_min
                ),
                GraphNodeKind::ColorRamp { ramp } => {
                    let t_expr = slot_expr(id, "a", "0.5");
                    if ramp.stops.is_empty() {
                        format!("    let n_{id}: vec4<f32> = vec4<f32>(1.0);\n")
                    } else if ramp.stops.len() == 1 {
                        let c = ramp.stops[0].color;
                        format!(
                            "    let n_{id}: vec4<f32> = vec4<f32>({:.6}, {:.6}, {:.6}, {:.6});\n",
                            c.r, c.g, c.b, c.a
                        )
                    } else {
                        let first = ramp.stops[0].color;
                        let mut block = format!(
                            "    let t_{id}: f32 = clamp({t_expr}, 0.0, 1.0);\n    var n_{id}: vec4<f32> = vec4<f32>({:.6}, {:.6}, {:.6}, {:.6});\n",
                            first.r, first.g, first.b, first.a
                        );
                        for w in ramp.stops.windows(2) {
                            let span = (w[1].position - w[0].position).max(1e-5);
                            let c0 = w[0].color;
                            let c1 = w[1].color;
                            block.push_str(&format!(
                                "    if (t_{id} >= {:.6}) {{ n_{id} = mix(vec4<f32>({:.6},{:.6},{:.6},{:.6}), vec4<f32>({:.6},{:.6},{:.6},{:.6}), clamp((t_{id} - {:.6}) / {:.6}, 0.0, 1.0)); }}\n",
                                w[0].position, c0.r, c0.g, c0.b, c0.a, c1.r, c1.g, c1.b, c1.a, w[0].position, span
                            ));
                        }
                        block
                    }
                }
                GraphNodeKind::Gradient { angle_deg } => {
                    let (s, c) = angle_deg.to_radians().sin_cos();
                    let u_in = slot_expr(id, "uv", "uv");
                    format!(
                        "    let n_{id}: f32 = clamp({u_in}.x * {:.6} + {u_in}.y * {:.6}, 0.0, 1.0);\n",
                        c, s
                    )
                }
                GraphNodeKind::Pattern { pattern, scale } => {
                    let u_in = slot_expr(id, "uv", "uv");
                    match pattern {
                        PatternKind::Checker => format!(
                            "    let n_{id}: f32 = f32((i32(floor({u_in}.x * {:.4})) + i32(floor({u_in}.y * {:.4}))) & 1);\n",
                            scale, scale
                        ),
                        PatternKind::Stripes => format!(
                            "    let n_{id}: f32 = f32(i32(floor({u_in}.x * {:.4})) & 1);\n",
                            scale
                        ),
                        PatternKind::Brick => format!(
                            "    let p_{id}: vec2<f32> = {u_in} * {:.4};\n    let r_{id}: f32 = select(0.5, 0.0, (i32(floor(p_{id}.y)) & 1) == 0);\n    let n_{id}: f32 = select(1.0, 0.0, fract(p_{id}.x + r_{id}) < 0.06 || fract(p_{id}.y) < 0.08);\n",
                            scale
                        ),
                        PatternKind::Weave => format!(
                            "    let p_{id}: vec2<f32> = {u_in} * {:.4};\n    let n_{id}: f32 = 0.5 * (abs(sin(p_{id}.x * 3.1415926)) + abs(sin(p_{id}.y * 3.1415926)));\n",
                            scale
                        ),
                        PatternKind::Voronoi => format!(
                            "    let p_{id}: vec2<f32> = {u_in} * {:.4};\n    let f_{id}: vec2<f32> = fract(p_{id}) - vec2<f32>(0.5);\n    let n_{id}: f32 = clamp(length(f_{id}) * 1.4142, 0.0, 1.0);\n",
                            scale
                        ),
                    }
                }
                GraphNodeKind::Blend { mode } => {
                    let a = slot_expr(id, "a", "vec4<f32>(0.5, 0.5, 0.5, 1.0)");
                    let b = slot_expr(id, "b", "vec4<f32>(1.0, 1.0, 1.0, 1.0)");
                    let t = slot_expr(id, "t", "0.5");
                    let mixed = match mode {
                        BlendMode::Normal => b.clone(),
                        BlendMode::Multiply => format!("({a} * {b})"),
                        BlendMode::Screen => {
                            format!(
                                "(vec4<f32>(1.0) - (vec4<f32>(1.0) - {a}) * (vec4<f32>(1.0) - {b}))"
                            )
                        }
                        BlendMode::Overlay => format!(
                            "select(vec4<f32>(1.0) - 2.0 * (vec4<f32>(1.0) - {a}) * (vec4<f32>(1.0) - {b}), 2.0 * {a} * {b}, {a} < vec4<f32>(0.5))"
                        ),
                        BlendMode::Add => format!("min({a} + {b}, vec4<f32>(4.0))"),
                        BlendMode::SoftLight => {
                            format!("((vec4<f32>(1.0) - 2.0 * {b}) * {a} * {a} + 2.0 * {b} * {a})")
                        }
                    };
                    format!(
                        "    let n_{id}: vec4<f32> = vec4<f32>(mix({a}.rgb, ({mixed}).rgb, clamp({t}, 0.0, 1.0)), {a}.a);\n"
                    )
                }
                GraphNodeKind::ColorAdjust {
                    hue_shift_deg,
                    saturation,
                    value,
                } => {
                    let a = slot_expr(id, "a", "vec4<f32>(1.0)");
                    let _ = hue_shift_deg;
                    format!(
                        "    let c_{id}: vec4<f32> = {a};\n    let lum_{id}: f32 = dot(c_{id}.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));\n    let n_{id}: vec4<f32> = vec4<f32>(max(mix(vec3<f32>(lum_{id}), c_{id}.rgb, {:.6}) * {:.6}, vec3<f32>(0.0)), c_{id}.a);\n",
                        saturation, value
                    )
                }
                GraphNodeKind::HeightToNormal { strength } => {
                    let h = slot_expr(id, "a", "0.5");
                    let z = 1.0 / strength.abs().max(0.01);
                    format!(
                        "    let n_{id}: vec3<f32> = normalize(vec3<f32>(({h} - 0.5) * 2.0, 0.0, {:.6}));\n",
                        z
                    )
                }
            };
            src.push_str(&line);
        }

        let bc = self
            .outputs
            .base_color
            .map(|id| format!("n_{id}"))
            .unwrap_or_else(|| "vec4<f32>(0.7, 0.7, 0.7, 1.0)".into());
        let met = self
            .outputs
            .metallic
            .map(|id| format!("clamp(n_{id}, 0.0, 1.0)"))
            .unwrap_or_else(|| "0.0".into());
        let rgh = self
            .outputs
            .roughness
            .map(|id| format!("clamp(n_{id}, 0.04, 1.0)"))
            .unwrap_or_else(|| "0.5".into());
        let ao = self
            .outputs
            .ao
            .map(|id| format!("clamp(n_{id}, 0.0, 1.0)"))
            .unwrap_or_else(|| "1.0".into());
        let op = self
            .outputs
            .opacity
            .map(|id| format!("clamp(n_{id}, 0.0, 1.0)"))
            .unwrap_or_else(|| "1.0".into());

        src.push_str(&format!(
            "    return GraphOut({bc}, {met}, {rgh}, {ao}, {op});\n}}\n"
        ));
        Ok(src)
    }
}

fn expected_input_type(kind: &GraphNodeKind, slot: &str) -> Option<PortType> {
    match (kind, slot) {
        (
            GraphNodeKind::Add
            | GraphNodeKind::Subtract
            | GraphNodeKind::Multiply
            | GraphNodeKind::Divide
            | GraphNodeKind::Min
            | GraphNodeKind::Max
            | GraphNodeKind::Power,
            "a" | "b",
        )
        | (
            GraphNodeKind::Clamp { .. }
            | GraphNodeKind::Abs
            | GraphNodeKind::Smoothstep { .. }
            | GraphNodeKind::Remap { .. }
            | GraphNodeKind::ColorRamp { .. }
            | GraphNodeKind::HeightToNormal { .. },
            "a",
        )
        | (GraphNodeKind::Mix | GraphNodeKind::Blend { .. }, "t") => Some(PortType::Scalar),
        (GraphNodeKind::Mix | GraphNodeKind::Blend { .. }, "a" | "b")
        | (GraphNodeKind::ColorAdjust { .. }, "a") => Some(PortType::Color),
        (GraphNodeKind::Gradient { .. } | GraphNodeKind::Pattern { .. }, "uv") => {
            Some(PortType::Vec2)
        }
        (GraphNodeKind::Noise { .. }, "pos") => Some(PortType::Vec3),
        _ => None,
    }
}

fn eval_pattern(kind: PatternKind, uv: Vec2) -> f32 {
    match kind {
        PatternKind::Checker => {
            if ((uv.x.floor() as i32 + uv.y.floor() as i32).rem_euclid(2)) == 0 {
                1.0
            } else {
                0.0
            }
        }
        PatternKind::Stripes => {
            if (uv.x.floor() as i32).rem_euclid(2) == 0 {
                1.0
            } else {
                0.0
            }
        }
        PatternKind::Brick => {
            let row = uv.y.floor() as i32;
            let shift = if row.rem_euclid(2) == 0 { 0.0 } else { 0.5 };
            let fx = (uv.x + shift).fract().abs();
            let fy = uv.y.fract().abs();
            if fx < 0.06 || fy < 0.08 { 0.0 } else { 1.0 }
        }
        PatternKind::Weave => {
            let wx = (uv.x * std::f32::consts::PI).sin().abs();
            let wy = (uv.y * std::f32::consts::PI).sin().abs();
            0.5 * (wx + wy)
        }
        PatternKind::Voronoi => {
            let cell = uv.floor();
            let mut min_d = 9.0_f32;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let nb = cell + Vec2::new(dx as f32, dy as f32);
                    let rx = (nb.x * 127.1 + nb.y * 311.7).sin() * 43758.547;
                    let ry = (nb.x * 269.5 + nb.y * 183.3).sin() * 43758.547;
                    let pt = nb + Vec2::new(rx.fract().abs(), ry.fract().abs());
                    min_d = min_d.min((uv - pt).length());
                }
            }
            min_d.clamp(0.0, 1.0)
        }
    }
}
