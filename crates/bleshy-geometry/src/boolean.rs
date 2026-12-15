//! Constructive Solid Geometry (CSG) boolean engine: exact-`f64` BSP plane-splitting
//! for closed manifold solids (`Union`, `Intersection`, `Difference`, nested trees),
//! watertightness validation, and explicit controlled SDF/voxel fallback for open/messy inputs.

use crate::modeling::weld_vertices;
use bleshy_core::{BleshyError, BleshyResult, ErrorCode, ResourceBudgets};
use bleshy_math::{DVec3, Vec2, Vec3, normalize_safe};
use bleshy_mesh::{EditFace, EditVertex, EditableMesh, MeshStats};
use bleshy_spatial::MeshBvh;
use serde::{Deserialize, Serialize};

/// Boolean set operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BooleanOp {
    Union,
    Intersection,
    Difference,
}

/// Nested CSG expression tree supporting cutters and compound assemblies.
#[derive(Debug, Clone)]
pub enum BooleanTree {
    Leaf(EditableMesh),
    Node {
        op: BooleanOp,
        left: Box<BooleanTree>,
        right: Box<BooleanTree>,
    },
}

/// Configuration for CSG execution.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BooleanOptions {
    /// If inputs are open/non-manifold, allow falling back to bounded voxel SDF boolean.
    pub allow_sdf_fallback: bool,
    pub fallback_resolution: u32,
    pub weld_epsilon: f32,
    /// Use BVH-localized overlap splitting so non-overlapping triangles bypass BSP splitting.
    #[serde(default = "default_bvh_localization")]
    pub use_bvh_localization: bool,
}

fn default_bvh_localization() -> bool {
    true
}

impl Default for BooleanOptions {
    fn default() -> Self {
        Self {
            allow_sdf_fallback: true,
            fallback_resolution: 40,
            weld_epsilon: 1e-5,
            use_bvh_localization: true,
        }
    }
}

/// Execution report returned alongside the resulting mesh.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BooleanReport {
    pub op: BooleanOp,
    pub used_fallback: bool,
    pub used_bvh_localization: bool,
    pub localized_lhs_tris: usize,
    pub localized_rhs_tris: usize,
    pub passthrough_tris: usize,
    pub warnings: Vec<String>,
    pub stats: MeshStats,
}

/// Execute a nested CSG tree.
pub fn execute_boolean_tree(
    tree: &BooleanTree,
    options: BooleanOptions,
    budgets: &ResourceBudgets,
) -> BleshyResult<(EditableMesh, Vec<BooleanReport>)> {
    match tree {
        BooleanTree::Leaf(m) => Ok((m.clone(), Vec::new())),
        BooleanTree::Node { op, left, right } => {
            let (lm, mut reports) = execute_boolean_tree(left, options, budgets)?;
            let (rm, r_reports) = execute_boolean_tree(right, options, budgets)?;
            reports.extend(r_reports);
            let (res, rep) = execute_boolean(&lm, &rm, *op, options, budgets)?;
            reports.push(rep);
            Ok((res, reports))
        }
    }
}

/// Execute a single CSG boolean (`Union`, `Intersection`, `Difference`) between two meshes.
/// shortcut: f64 BSP plane-splitting (with explicit open-mesh SDF fallback), upgrade to exact rational/Manifold kernel in Milestone II for high-triangle coplanar CAD stress cases.
pub fn execute_boolean(
    lhs: &EditableMesh,
    rhs: &EditableMesh,
    op: BooleanOp,
    options: BooleanOptions,
    budgets: &ResourceBudgets,
) -> BleshyResult<(EditableMesh, BooleanReport)> {
    let l_rm = lhs.to_render_mesh();
    let r_rm = rhs.to_render_mesh();
    l_rm.validate_basic(budgets)?;
    r_rm.validate_basic(budgets)?;
    let l_stats = l_rm.compute_stats();
    let r_stats = r_rm.compute_stats();

    let mut warnings = Vec::new();
    let inputs_clean = l_stats.triangle_count > 0
        && r_stats.triangle_count > 0
        && l_stats.boundary_edges == 0
        && r_stats.boundary_edges == 0
        && l_stats.non_manifold_edges == 0
        && r_stats.non_manifold_edges == 0;

    if !inputs_clean {
        if !options.allow_sdf_fallback {
            return Err(BleshyError::new(
                ErrorCode::NonManifoldTopology,
                format!(
                    "CSG boolean requires closed manifold meshes (lhs boundary={}, non_manifold={}; rhs boundary={}, non_manifold={})",
                    l_stats.boundary_edges,
                    l_stats.non_manifold_edges,
                    r_stats.boundary_edges,
                    r_stats.non_manifold_edges
                ),
            )
            .with_remediation("repair input meshes first or enable allow_sdf_fallback"));
        }
        warnings.push(
            "Input mesh(es) open or non-manifold; executed bounded voxel SDF boolean fallback"
                .into(),
        );
        let fallback =
            voxel_boolean_fallback(&l_rm, &r_rm, op, options.fallback_resolution, budgets)?;
        let stats = fallback.to_render_mesh().compute_stats();
        return Ok((
            fallback,
            BooleanReport {
                op,
                used_fallback: true,
                used_bvh_localization: false,
                localized_lhs_tris: 0,
                localized_rhs_tris: 0,
                passthrough_tris: 0,
                warnings,
                stats,
            },
        ));
    }

    if options.use_bvh_localization
        && let Some((out, report)) =
            execute_boolean_bvh_localized(&l_rm, &r_rm, op, options, budgets, warnings.clone())?
    {
        return Ok((out, report));
    }

    let polys_a = mesh_to_bsp_polys(&l_rm);
    let polys_b = mesh_to_bsp_polys(&r_rm);

    let max_polys = budgets.max_triangles.min(250_000);
    let mut poly_count = polys_a.len() + polys_b.len();
    let mut a = BspNode::build(polys_a, 0, &mut poly_count, max_polys)?;
    let mut b = BspNode::build(polys_b, 0, &mut poly_count, max_polys)?;

    match op {
        BooleanOp::Union => {
            a.clip_to(&b, &mut poly_count, max_polys)?;
            b.clip_to(&a, &mut poly_count, max_polys)?;
            b.invert();
            b.clip_to(&a, &mut poly_count, max_polys)?;
            b.invert();
            a.extend_polys(b.all_polygons(), &mut poly_count, max_polys)?;
        }
        BooleanOp::Difference => {
            a.invert();
            a.clip_to(&b, &mut poly_count, max_polys)?;
            b.clip_to(&a, &mut poly_count, max_polys)?;
            b.invert();
            b.clip_to(&a, &mut poly_count, max_polys)?;
            b.invert();
            a.extend_polys(b.all_polygons(), &mut poly_count, max_polys)?;
            a.invert();
        }
        BooleanOp::Intersection => {
            a.invert();
            b.clip_to(&a, &mut poly_count, max_polys)?;
            b.invert();
            a.clip_to(&b, &mut poly_count, max_polys)?;
            b.clip_to(&a, &mut poly_count, max_polys)?;
            a.extend_polys(b.all_polygons(), &mut poly_count, max_polys)?;
            a.invert();
        }
    }

    let out_polys = a.all_polygons();
    budgets.check_triangles(out_polys.len() * 2)?;

    let mut out = bsp_polys_to_mesh(&out_polys);
    weld_vertices(&mut out, options.weld_epsilon)?;
    let stats = out.to_render_mesh().compute_stats();

    Ok((
        out,
        BooleanReport {
            op,
            used_fallback: false,
            used_bvh_localization: false,
            localized_lhs_tris: l_stats.triangle_count,
            localized_rhs_tris: r_stats.triangle_count,
            passthrough_tris: 0,
            warnings,
            stats,
        },
    ))
}

/// BVH-localized hybrid CSG:
/// 1. Partitions LHS/RHS triangles into overlapping (near) and non-overlapping (far) sets via `MeshBvh`.
/// 2. Splits each overlapping triangle ONLY against the planes of opposite triangles whose AABBs overlap it.
/// 3. Classifies every far triangle and near fragment via 3-ray majority-vote `MeshBvh` inside/outside tests.
/// 4. Preserves all untouched far triangles verbatim (zero unnecessary splits, full UV/material fidelity).
fn execute_boolean_bvh_localized(
    l_rm: &bleshy_mesh::RenderMesh,
    r_rm: &bleshy_mesh::RenderMesh,
    op: BooleanOp,
    options: BooleanOptions,
    budgets: &ResourceBudgets,
    warnings: Vec<String>,
) -> BleshyResult<Option<(EditableMesh, BooleanReport)>> {
    let bvh_l = MeshBvh::build(&l_rm.positions, &l_rm.indices);
    let bvh_r = MeshBvh::build(&r_rm.positions, &r_rm.indices);
    let polys_l = mesh_to_bsp_polys(l_rm);
    let polys_r = mesh_to_bsp_polys(r_rm);

    let max_polys = budgets.max_triangles.min(250_000);
    let mut out_polys: Vec<BspPolygon> = Vec::with_capacity(polys_l.len() + polys_r.len());
    let mut localized_lhs = 0usize;
    let mut localized_rhs = 0usize;
    let mut passthrough = 0usize;

    // Helper: process side A against opposite B.
    let mut process_side = |polys_a: &[BspPolygon],
                            polys_b: &[BspPolygon],
                            bvh_b: &MeshBvh,
                            is_lhs: bool|
     -> BleshyResult<()> {
        for poly in polys_a {
            let bb = poly_aabb(poly);
            let candidates = bvh_b.query_aabb(&bb);
            let fragments = if candidates.is_empty() {
                passthrough += 1;
                vec![poly.clone()]
            } else {
                if is_lhs {
                    localized_lhs += 1;
                } else {
                    localized_rhs += 1;
                }
                let mut frags = vec![poly.clone()];
                for &bi in &candidates {
                    if bi >= polys_b.len() {
                        continue;
                    }
                    let split_plane = polys_b[bi].plane;
                    let mut next = Vec::with_capacity(frags.len());
                    for f in frags {
                        let mut front = Vec::new();
                        let mut back = Vec::new();
                        let mut coplanar = Vec::new();
                        split_plane.split_polygon(f, Some(&mut coplanar), &mut front, &mut back);
                        next.extend(coplanar);
                        next.extend(front);
                        next.extend(back);
                        if next.len() > 2048 {
                            return Err(BleshyError::new(
                                ErrorCode::BudgetExceeded,
                                "localized CSG fragment split limit exceeded",
                            ));
                        }
                    }
                    frags = next;
                }
                frags
            };

            for mut frag in fragments {
                if frag.verts.len() < 3 {
                    continue;
                }
                let centroid = poly_centroid(&frag);
                let normal = frag.plane.normal.as_vec3();
                let cls = classify_point_against_bvh(centroid, normal, bvh_b);
                let (keep, flip) = match (op, is_lhs, cls) {
                    // Union: keep outside from both; for coplanar same-normal keep LHS once.
                    (BooleanOp::Union, true, PointClass::Outside | PointClass::CoplanarSame) => {
                        (true, false)
                    }
                    (BooleanOp::Union, false, PointClass::Outside) => (true, false),
                    // Difference (LHS - RHS): keep LHS outside RHS (or coplanar opposite), keep RHS inside LHS flipped.
                    (
                        BooleanOp::Difference,
                        true,
                        PointClass::Outside | PointClass::CoplanarOpposite,
                    ) => (true, false),
                    (BooleanOp::Difference, false, PointClass::Inside) => (true, true),
                    // Intersection: keep inside from both; coplanar same-normal keep LHS once.
                    (
                        BooleanOp::Intersection,
                        true,
                        PointClass::Inside | PointClass::CoplanarSame,
                    ) => (true, false),
                    (BooleanOp::Intersection, false, PointClass::Inside) => (true, false),
                    _ => (false, false),
                };
                if keep {
                    if flip {
                        frag.flip();
                    }
                    out_polys.push(frag);
                    if out_polys.len() > max_polys {
                        return Err(BleshyError::new(
                            ErrorCode::BudgetExceeded,
                            format!("localized CSG polygon budget exceeded ({max_polys})"),
                        ));
                    }
                }
            }
        }
        Ok(())
    };

    process_side(&polys_l, &polys_r, &bvh_r, true)?;
    process_side(&polys_r, &polys_l, &bvh_l, false)?;

    budgets.check_triangles(out_polys.len() * 2)?;
    let mut out = bsp_polys_to_mesh(&out_polys);
    weld_vertices(&mut out, options.weld_epsilon)?;
    let stats = out.to_render_mesh().compute_stats();

    Ok(Some((
        out,
        BooleanReport {
            op,
            used_fallback: false,
            used_bvh_localization: true,
            localized_lhs_tris: localized_lhs,
            localized_rhs_tris: localized_rhs,
            passthrough_tris: passthrough,
            warnings,
            stats,
        },
    )))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PointClass {
    Inside,
    Outside,
    CoplanarSame,
    CoplanarOpposite,
}

fn poly_aabb(poly: &BspPolygon) -> bleshy_math::Aabb {
    let mut bb = bleshy_math::Aabb::EMPTY;
    for v in &poly.verts {
        bb.expand_point(v.pos.as_vec3());
    }
    bb.min -= Vec3::splat(1e-4);
    bb.max += Vec3::splat(1e-4);
    bb
}

fn poly_centroid(poly: &BspPolygon) -> Vec3 {
    let mut sum = DVec3::ZERO;
    for v in &poly.verts {
        sum += v.pos;
    }
    (sum / (poly.verts.len().max(1) as f64)).as_vec3()
}

fn classify_point_against_bvh(point: Vec3, normal: Vec3, bvh: &MeshBvh) -> PointClass {
    if let Some(cp) = bvh.closest_point(point)
        && cp.distance_sq < 1e-8
    {
        // Check coplanar normal alignment via short probe along face normal.
        let out_in = point_inside_bvh(point + normal * 2e-4, bvh);
        let in_in = point_inside_bvh(point - normal * 2e-4, bvh);
        if !out_in && in_in {
            return PointClass::CoplanarSame;
        }
        if out_in && !in_in {
            return PointClass::CoplanarOpposite;
        }
    }
    if point_inside_bvh(point, bvh) {
        PointClass::Inside
    } else {
        PointClass::Outside
    }
}

/// Robust 3-ray majority-vote inside/outside classification for a closed manifold BVH.
fn point_inside_bvh(point: Vec3, bvh: &MeshBvh) -> bool {
    if !bvh.bounds().contains_point(point) {
        return false;
    }
    const DIRS: [Vec3; 3] = [
        Vec3::new(0.873_421, 0.317_281, 0.371_912),
        Vec3::new(-0.291_843, 0.913_217, -0.284_901),
        Vec3::new(0.411_073, -0.273_519, 0.870_204),
    ];
    let mut inside_votes = 0u32;
    for d in DIRS {
        let ray = bleshy_math::Ray::new(point, d);
        if let Some(hit) = bvh.ray_intersect(&ray, 1e-5, f32::INFINITY, false)
            && !hit.front_facing
        {
            inside_votes += 1;
        }
    }
    inside_votes >= 2
}

#[derive(Clone)]
struct BspVertex {
    pos: DVec3,
    uv: Vec2,
    color: [f32; 4],
}

impl BspVertex {
    fn lerp(&self, other: &Self, t: f64) -> Self {
        let tf = t as f32;
        Self {
            pos: self.pos.lerp(other.pos, t),
            uv: self.uv.lerp(other.uv, tf),
            color: [
                self.color[0] + (other.color[0] - self.color[0]) * tf,
                self.color[1] + (other.color[1] - self.color[1]) * tf,
                self.color[2] + (other.color[2] - self.color[2]) * tf,
                self.color[3] + (other.color[3] - self.color[3]) * tf,
            ],
        }
    }
}

#[derive(Clone, Copy)]
struct BspPlane {
    normal: DVec3,
    w: f64,
}

impl BspPlane {
    fn from_points(a: DVec3, b: DVec3, c: DVec3) -> Option<Self> {
        let n = (b - a).cross(c - a);
        let len = n.length();
        if len < 1e-11 {
            return None;
        }
        let nu = n / len;
        Some(Self {
            normal: nu,
            w: nu.dot(a),
        })
    }

    fn flip(&mut self) {
        self.normal = -self.normal;
        self.w = -self.w;
    }

    fn split_polygon(
        &self,
        poly: BspPolygon,
        coplanar: Option<&mut Vec<BspPolygon>>,
        front: &mut Vec<BspPolygon>,
        back: &mut Vec<BspPolygon>,
    ) {
        const EPS: f64 = 1e-6;
        const COPLANAR: u8 = 0;
        const FRONT: u8 = 1;
        const BACK: u8 = 2;
        const SPANNING: u8 = 3;

        let mut poly_type = 0u8;
        let mut types = Vec::with_capacity(poly.verts.len());
        for v in &poly.verts {
            let t = self.normal.dot(v.pos) - self.w;
            let cls = if t < -EPS {
                BACK
            } else if t > EPS {
                FRONT
            } else {
                COPLANAR
            };
            poly_type |= cls;
            types.push(cls);
        }

        match poly_type {
            COPLANAR => {
                if let Some(co) = coplanar {
                    co.push(poly);
                } else if self.normal.dot(poly.plane.normal) > 0.0 {
                    front.push(poly);
                } else {
                    back.push(poly);
                }
            }
            FRONT => front.push(poly),
            BACK => back.push(poly),
            SPANNING => {
                let mut f = Vec::new();
                let mut b = Vec::new();
                let k = poly.verts.len();
                for i in 0..k {
                    let j = (i + 1) % k;
                    let ti = types[i];
                    let tj = types[j];
                    let vi = &poly.verts[i];
                    let vj = &poly.verts[j];
                    if ti != BACK {
                        f.push(vi.clone());
                    }
                    if ti != FRONT {
                        b.push(vi.clone());
                    }
                    if (ti | tj) == SPANNING {
                        let denom = self.normal.dot(vj.pos - vi.pos);
                        if denom.abs() > 1e-12 {
                            let t = ((self.w - self.normal.dot(vi.pos)) / denom).clamp(0.0, 1.0);
                            let mid = vi.lerp(vj, t);
                            f.push(mid.clone());
                            b.push(mid);
                        }
                    }
                }
                if f.len() >= 3 {
                    front.push(BspPolygon {
                        verts: f,
                        plane: poly.plane,
                        mat_slot: poly.mat_slot,
                        region: poly.region.clone(),
                    });
                }
                if b.len() >= 3 {
                    back.push(BspPolygon {
                        verts: b,
                        plane: poly.plane,
                        mat_slot: poly.mat_slot,
                        region: poly.region,
                    });
                }
            }
            _ => {}
        }
    }
}

#[derive(Clone)]
struct BspPolygon {
    verts: Vec<BspVertex>,
    plane: BspPlane,
    mat_slot: u32,
    region: String,
}

impl BspPolygon {
    fn flip(&mut self) {
        self.verts.reverse();
        self.plane.flip();
    }
}

struct BspNode {
    plane: Option<BspPlane>,
    front: Option<Box<BspNode>>,
    back: Option<Box<BspNode>>,
    polygons: Vec<BspPolygon>,
}

const MAX_BSP_DEPTH: usize = 48;

impl BspNode {
    fn empty() -> Self {
        Self {
            plane: None,
            front: None,
            back: None,
            polygons: Vec::new(),
        }
    }

    fn build(
        polygons: Vec<BspPolygon>,
        depth: usize,
        poly_count: &mut usize,
        max_polys: usize,
    ) -> BleshyResult<Self> {
        let mut node = Self::empty();
        node.insert(polygons, depth, poly_count, max_polys)?;
        Ok(node)
    }

    fn insert(
        &mut self,
        polygons: Vec<BspPolygon>,
        depth: usize,
        poly_count: &mut usize,
        max_polys: usize,
    ) -> BleshyResult<()> {
        if polygons.is_empty() {
            return Ok(());
        }
        if *poly_count > max_polys {
            return Err(BleshyError::budget_exceeded(
                format!("BSP boolean split exceeded budget ({max_polys} polygons)"),
                "simplify operands or use SDF boolean fallback",
            ));
        }
        if depth >= MAX_BSP_DEPTH {
            self.polygons.extend(polygons);
            return Ok(());
        }
        let plane = *self.plane.get_or_insert(polygons[0].plane);
        let mut front = Vec::new();
        let mut back = Vec::new();
        let in_len = polygons.len();
        let pre_coplanar = self.polygons.len();
        for p in polygons {
            plane.split_polygon(p, Some(&mut self.polygons), &mut front, &mut back);
        }
        let out_len = (self.polygons.len() - pre_coplanar) + front.len() + back.len();
        if out_len > in_len {
            *poly_count += out_len - in_len;
        }
        if !front.is_empty() {
            self.front
                .get_or_insert_with(|| Box::new(Self::empty()))
                .insert(front, depth + 1, poly_count, max_polys)?;
        }
        if !back.is_empty() {
            self.back
                .get_or_insert_with(|| Box::new(Self::empty()))
                .insert(back, depth + 1, poly_count, max_polys)?;
        }
        Ok(())
    }

    fn invert(&mut self) {
        for p in &mut self.polygons {
            p.flip();
        }
        if let Some(ref mut plane) = self.plane {
            plane.flip();
        }
        if let Some(ref mut f) = self.front {
            f.invert();
        }
        if let Some(ref mut b) = self.back {
            b.invert();
        }
        std::mem::swap(&mut self.front, &mut self.back);
    }

    fn clip_polygons(
        &self,
        polygons: Vec<BspPolygon>,
        poly_count: &mut usize,
        max_polys: usize,
    ) -> BleshyResult<Vec<BspPolygon>> {
        if *poly_count > max_polys {
            return Err(BleshyError::budget_exceeded(
                format!("BSP boolean clipping exceeded budget ({max_polys} polygons)"),
                "simplify operands or use SDF boolean fallback",
            ));
        }
        let Some(plane) = self.plane else {
            return Ok(polygons);
        };
        let mut front = Vec::new();
        let mut back = Vec::new();
        let in_len = polygons.len();
        for p in polygons {
            plane.split_polygon(p, None, &mut front, &mut back);
        }
        let split_len = front.len() + back.len();
        if split_len > in_len {
            *poly_count += split_len - in_len;
        }
        let mut front_out = if let Some(ref f) = self.front {
            f.clip_polygons(front, poly_count, max_polys)?
        } else {
            front
        };
        let back_out = if let Some(ref b) = self.back {
            b.clip_polygons(back, poly_count, max_polys)?
        } else {
            Vec::new()
        };
        front_out.extend(back_out);
        Ok(front_out)
    }

    fn clip_to(
        &mut self,
        other: &BspNode,
        poly_count: &mut usize,
        max_polys: usize,
    ) -> BleshyResult<()> {
        self.polygons =
            other.clip_polygons(std::mem::take(&mut self.polygons), poly_count, max_polys)?;
        if let Some(ref mut f) = self.front {
            f.clip_to(other, poly_count, max_polys)?;
        }
        if let Some(ref mut b) = self.back {
            b.clip_to(other, poly_count, max_polys)?;
        }
        Ok(())
    }

    fn extend_polys(
        &mut self,
        polygons: Vec<BspPolygon>,
        poly_count: &mut usize,
        max_polys: usize,
    ) -> BleshyResult<()> {
        self.insert(polygons, 0, poly_count, max_polys)
    }

    fn all_polygons(&self) -> Vec<BspPolygon> {
        let mut out = self.polygons.clone();
        if let Some(ref f) = self.front {
            out.extend(f.all_polygons());
        }
        if let Some(ref b) = self.back {
            out.extend(b.all_polygons());
        }
        out
    }
}

fn mesh_to_bsp_polys(rm: &bleshy_mesh::RenderMesh) -> Vec<BspPolygon> {
    let mut polys = Vec::with_capacity(rm.triangle_count());
    let submeshes = if rm.submeshes.is_empty() {
        vec![bleshy_mesh::Submesh {
            index_offset: 0,
            index_count: rm.indices.len() as u32,
            material_slot: 0,
            region: "default".into(),
        }]
    } else {
        rm.submeshes.clone()
    };
    for sub in submeshes {
        let start = sub.index_offset as usize;
        let end = (start + sub.index_count as usize).min(rm.indices.len());
        for tri in rm.indices[start..end].chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            let p0 = rm.positions[i0].as_dvec3();
            let p1 = rm.positions[i1].as_dvec3();
            let p2 = rm.positions[i2].as_dvec3();
            if let Some(plane) = BspPlane::from_points(p0, p1, p2) {
                polys.push(BspPolygon {
                    verts: vec![
                        BspVertex {
                            pos: p0,
                            uv: rm.uvs.get(i0).copied().unwrap_or(Vec2::ZERO),
                            color: rm.colors.get(i0).copied().unwrap_or([1.0; 4]),
                        },
                        BspVertex {
                            pos: p1,
                            uv: rm.uvs.get(i1).copied().unwrap_or(Vec2::ZERO),
                            color: rm.colors.get(i1).copied().unwrap_or([1.0; 4]),
                        },
                        BspVertex {
                            pos: p2,
                            uv: rm.uvs.get(i2).copied().unwrap_or(Vec2::ZERO),
                            color: rm.colors.get(i2).copied().unwrap_or([1.0; 4]),
                        },
                    ],
                    plane,
                    mat_slot: sub.material_slot,
                    region: sub.region.clone(),
                });
            }
        }
    }
    polys
}

fn bsp_polys_to_mesh(polys: &[BspPolygon]) -> EditableMesh {
    let mut mesh = EditableMesh::empty();
    for p in polys {
        if p.verts.len() < 3 {
            continue;
        }
        let mut ids = Vec::with_capacity(p.verts.len());
        for v in &p.verts {
            ids.push(
                mesh.add_vertex(
                    EditVertex::new(Vec3::new(v.pos.x as f32, v.pos.y as f32, v.pos.z as f32))
                        .with_uv(v.uv)
                        .with_color(v.color),
                ),
            );
        }
        mesh.add_face(EditFace {
            vertices: ids,
            material_slot: p.mat_slot,
            region: p.region.clone(),
            smooth_group: 0,
        });
    }
    mesh
}

/// Bounded voxel SDF fallback for open or non-manifold CSG operands using BVH signed distance.
fn voxel_boolean_fallback(
    lhs: &bleshy_mesh::RenderMesh,
    rhs: &bleshy_mesh::RenderMesh,
    op: BooleanOp,
    resolution: u32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    let res = resolution.clamp(12, budgets.max_sdf_resolution.min(64));
    budgets.check_sdf_grid(res, res, res)?;

    let bounds = lhs.aabb().union(&rhs.aabb()).padded(0.15);
    let bvh_l = MeshBvh::build(&lhs.positions, &lhs.indices);
    let bvh_r = MeshBvh::build(&rhs.positions, &rhs.indices);

    let signed_dist = |p: Vec3, bvh: &MeshBvh, rm: &bleshy_mesh::RenderMesh| -> f32 {
        let Some(cp) = bvh.closest_point(p) else {
            return 100.0;
        };
        let dist = cp.distance_sq.sqrt();
        // Parity raycast along +X to estimate inside/outside sign.
        let mut hits = 0usize;
        let mut origin = p;
        let dir = Vec3::new(1.0, 0.137, 0.293).normalize();
        for _ in 0..16 {
            let ray = bleshy_math::Ray::new(origin, dir);
            if let Some(h) = bvh.ray_intersect(&ray, 1e-4, 1e4, false) {
                hits += 1;
                origin = h.point + dir * 2e-4;
            } else {
                break;
            }
        }
        let _ = rm;
        if hits % 2 == 1 { -dist } else { dist }
    };

    let size = bounds.size().max(Vec3::splat(1e-4));
    let step = size / res as f32;
    let mut grid = vec![0.0_f32; ((res + 1) * (res + 1) * (res + 1)) as usize];
    let stride_y = (res + 1) as usize;
    let stride_z = stride_y * stride_y;

    for z in 0..=res {
        for y in 0..=res {
            for x in 0..=res {
                let p = bounds.min + Vec3::new(x as f32, y as f32, z as f32) * step;
                let dl = signed_dist(p, &bvh_l, lhs);
                let dr = signed_dist(p, &bvh_r, rhs);
                let d = match op {
                    BooleanOp::Union => dl.min(dr),
                    BooleanOp::Intersection => dl.max(dr),
                    BooleanOp::Difference => dl.max(-dr),
                };
                grid[z as usize * stride_z + y as usize * stride_y + x as usize] = d;
            }
        }
    }

    // Surface Nets extraction over the sampled scalar grid.
    let mut mesh = EditableMesh::empty();
    let mut cell_vert = std::collections::HashMap::new();
    for z in 0..res {
        for y in 0..res {
            for x in 0..res {
                let idx = |dx: u32, dy: u32, dz: u32| -> f32 {
                    grid[(z + dz) as usize * stride_z
                        + (y + dy) as usize * stride_y
                        + (x + dx) as usize]
                };
                let mut inside = 0;
                let mut sum = Vec3::ZERO;
                let mut cnt = 0;
                for dz in 0..=1 {
                    for dy in 0..=1 {
                        for dx in 0..=1 {
                            if idx(dx, dy, dz) < 0.0 {
                                inside += 1;
                            }
                        }
                    }
                }
                if inside == 0 || inside == 8 {
                    continue;
                }
                // Average edge crossings inside cell.
                let base = bounds.min + Vec3::new(x as f32, y as f32, z as f32) * step;
                for &(a, b) in &[
                    ([0, 0, 0], [1, 0, 0]),
                    ([0, 1, 0], [1, 1, 0]),
                    ([0, 0, 1], [1, 0, 1]),
                    ([0, 1, 1], [1, 1, 1]),
                    ([0, 0, 0], [0, 1, 0]),
                    ([1, 0, 0], [1, 1, 0]),
                    ([0, 0, 1], [0, 1, 1]),
                    ([1, 0, 1], [1, 1, 1]),
                    ([0, 0, 0], [0, 0, 1]),
                    ([1, 0, 0], [1, 0, 1]),
                    ([0, 1, 0], [0, 1, 1]),
                    ([1, 1, 0], [1, 1, 1]),
                ] {
                    let va = idx(a[0], a[1], a[2]);
                    let vb = idx(b[0], b[1], b[2]);
                    if (va < 0.0) != (vb < 0.0) {
                        let t = (va / (va - vb)).clamp(0.0, 1.0);
                        let pa = base + Vec3::new(a[0] as f32, a[1] as f32, a[2] as f32) * step;
                        let pb = base + Vec3::new(b[0] as f32, b[1] as f32, b[2] as f32) * step;
                        sum += pa.lerp(pb, t);
                        cnt += 1;
                    }
                }
                let p = if cnt > 0 {
                    sum / cnt as f32
                } else {
                    base + step * 0.5
                };
                let g = normalize_safe(
                    Vec3::new(
                        idx(1, 0, 0) - idx(0, 0, 0),
                        idx(0, 1, 0) - idx(0, 0, 0),
                        idx(0, 0, 1) - idx(0, 0, 0),
                    ),
                    Vec3::Y,
                );
                let id = mesh.add_vertex(EditVertex::new(p).with_normal(g));
                cell_vert.insert((x, y, z), id);
            }
        }
    }

    let keys: Vec<(u32, u32, u32)> = cell_vert.keys().copied().collect();
    for (x, y, z) in keys {
        let g0 = grid[z as usize * stride_z + y as usize * stride_y + x as usize] < 0.0;
        if y > 0 && z > 0 {
            let g1 = grid[z as usize * stride_z + y as usize * stride_y + (x + 1) as usize] < 0.0;
            if g0 != g1
                && let (Some(&a), Some(&b), Some(&c), Some(&d)) = (
                    cell_vert.get(&(x, y - 1, z - 1)),
                    cell_vert.get(&(x, y, z - 1)),
                    cell_vert.get(&(x, y, z)),
                    cell_vert.get(&(x, y - 1, z)),
                )
            {
                mesh.add_face(EditFace::new(if g0 {
                    vec![a, b, c, d]
                } else {
                    vec![a, d, c, b]
                }));
            }
        }
        if x > 0 && z > 0 {
            let g1 = grid[z as usize * stride_z + (y + 1) as usize * stride_y + x as usize] < 0.0;
            if g0 != g1
                && let (Some(&a), Some(&b), Some(&c), Some(&d)) = (
                    cell_vert.get(&(x - 1, y, z - 1)),
                    cell_vert.get(&(x - 1, y, z)),
                    cell_vert.get(&(x, y, z)),
                    cell_vert.get(&(x, y, z - 1)),
                )
            {
                mesh.add_face(EditFace::new(if g0 {
                    vec![a, b, c, d]
                } else {
                    vec![a, d, c, b]
                }));
            }
        }
        if x > 0 && y > 0 {
            let g1 = grid[(z + 1) as usize * stride_z + y as usize * stride_y + x as usize] < 0.0;
            if g0 != g1
                && let (Some(&a), Some(&b), Some(&c), Some(&d)) = (
                    cell_vert.get(&(x - 1, y - 1, z)),
                    cell_vert.get(&(x, y - 1, z)),
                    cell_vert.get(&(x, y, z)),
                    cell_vert.get(&(x - 1, y, z)),
                )
            {
                mesh.add_face(EditFace::new(if g0 {
                    vec![a, b, c, d]
                } else {
                    vec![a, d, c, b]
                }));
            }
        }
    }
    Ok(mesh)
}
