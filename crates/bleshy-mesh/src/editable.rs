//! Editable polygon mesh (`EditableMesh`) with half-edge topology analysis, crease weights,
//! semantic face regions, and lossless triangulation into `RenderMesh`.

use crate::render_mesh::{RenderMesh, Submesh};
use bleshy_core::{MaterialId, RevisionId};
use bleshy_math::{Vec2, Vec3, normalize_safe, orthonormal_basis};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Editable mesh vertex carrying position and optional attributes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditVertex {
    pub position: Vec3,
    pub normal: Option<Vec3>,
    pub uv: Vec2,
    pub color: [f32; 4],
}

impl EditVertex {
    #[must_use]
    pub fn new(position: Vec3) -> Self {
        Self {
            position,
            normal: None,
            uv: Vec2::ZERO,
            color: [1.0, 1.0, 1.0, 1.0],
        }
    }

    #[must_use]
    pub fn with_uv(mut self, uv: Vec2) -> Self {
        self.uv = uv;
        self
    }

    #[must_use]
    pub fn with_normal(mut self, normal: Vec3) -> Self {
        self.normal = Some(normal);
        self
    }

    #[must_use]
    pub fn with_color(mut self, color: [f32; 4]) -> Self {
        self.color = color;
        self
    }
}

/// Polygon face (triangle, quad, or arbitrary simple n-gon) with material & semantic region metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditFace {
    pub vertices: Vec<u32>,
    pub material_slot: u32,
    pub region: String,
    /// `0` = flat shaded, `> 0` = smoothing group identifier.
    pub smooth_group: u32,
}

impl EditFace {
    #[must_use]
    pub fn new(vertices: Vec<u32>) -> Self {
        Self {
            vertices,
            material_slot: 0,
            region: "default".into(),
            smooth_group: 1,
        }
    }

    #[must_use]
    pub fn with_material(mut self, slot: u32) -> Self {
        self.material_slot = slot;
        self
    }

    #[must_use]
    pub fn with_region(mut self, region: impl Into<String>) -> Self {
        self.region = region.into();
        self
    }

    #[must_use]
    pub fn flat(mut self) -> Self {
        self.smooth_group = 0;
        self
    }
}

/// Directed half-edge entry built on demand from `EditableMesh`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HalfEdge {
    pub origin: u32,
    pub target: u32,
    pub face: u32,
    pub next: u32,
    pub prev: u32,
    pub twin: Option<u32>,
}

/// Topological classification of an undirected edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeClassification {
    Boundary,
    Manifold,
    FlippedManifold,
    NonManifold,
}

/// Indexed half-edge & adjacency view over an `EditableMesh`.
#[derive(Debug, Clone)]
pub struct HalfEdgeTopology {
    pub half_edges: Vec<HalfEdge>,
    pub vertex_faces: Vec<Vec<u32>>,
    pub vertex_neighbors: Vec<Vec<u32>>,
    pub edge_classifications: HashMap<(u32, u32), EdgeClassification>,
    pub edge_faces: HashMap<(u32, u32), Vec<u32>>,
}

impl HalfEdgeTopology {
    #[must_use]
    pub fn build(mesh: &EditableMesh) -> Self {
        let vcount = mesh.vertices.len();
        let mut half_edges = Vec::new();
        let mut vertex_faces = vec![Vec::new(); vcount];
        let mut directed_map: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
        let mut edge_faces: HashMap<(u32, u32), Vec<u32>> = HashMap::new();

        for (fi, face) in mesh.faces.iter().enumerate() {
            let k = face.vertices.len();
            if k < 3 {
                continue;
            }
            let base = half_edges.len() as u32;
            for i in 0..k {
                let u = face.vertices[i];
                let v = face.vertices[(i + 1) % k];
                let he_idx = base + i as u32;
                let next = base + ((i + 1) % k) as u32;
                let prev = base + ((i + k - 1) % k) as u32;
                half_edges.push(HalfEdge {
                    origin: u,
                    target: v,
                    face: fi as u32,
                    next,
                    prev,
                    twin: None,
                });
                if (u as usize) < vcount {
                    vertex_faces[u as usize].push(fi as u32);
                }
                directed_map.entry((u, v)).or_default().push(he_idx);
                let undir = canonical_edge(u, v);
                edge_faces.entry(undir).or_default().push(fi as u32);
            }
        }

        // Link twins where exactly one opposite half-edge exists.
        for i in 0..half_edges.len() {
            let (u, v) = (half_edges[i].origin, half_edges[i].target);
            if let Some(opposites) = directed_map.get(&(v, u))
                && opposites.len() == 1
                && directed_map.get(&(u, v)).is_some_and(|f| f.len() == 1)
            {
                half_edges[i].twin = Some(opposites[0]);
            }
        }

        // Classify undirected edges and gather unique 1-ring vertex neighbors.
        let mut edge_classifications = HashMap::with_capacity(edge_faces.len());
        let mut neighbor_sets: Vec<Vec<u32>> = vec![Vec::new(); vcount];
        for &(a, b) in edge_faces.keys() {
            let fwd = directed_map.get(&(a, b)).map_or(0, Vec::len);
            let rev = directed_map.get(&(b, a)).map_or(0, Vec::len);
            let cls = match (fwd, rev) {
                (1, 0) | (0, 1) => EdgeClassification::Boundary,
                (1, 1) => EdgeClassification::Manifold,
                (2, 0) | (0, 2) => EdgeClassification::FlippedManifold,
                _ => EdgeClassification::NonManifold,
            };
            edge_classifications.insert((a, b), cls);
            if (a as usize) < vcount && !neighbor_sets[a as usize].contains(&b) {
                neighbor_sets[a as usize].push(b);
            }
            if (b as usize) < vcount && !neighbor_sets[b as usize].contains(&a) {
                neighbor_sets[b as usize].push(a);
            }
        }

        Self {
            half_edges,
            vertex_faces,
            vertex_neighbors: neighbor_sets,
            edge_classifications,
            edge_faces,
        }
    }

    #[must_use]
    pub fn boundary_edge_count(&self) -> usize {
        self.edge_classifications
            .values()
            .filter(|&&c| c == EdgeClassification::Boundary)
            .count()
    }

    #[must_use]
    pub fn non_manifold_edge_count(&self) -> usize {
        self.edge_classifications
            .values()
            .filter(|&&c| {
                matches!(
                    c,
                    EdgeClassification::NonManifold | EdgeClassification::FlippedManifold
                )
            })
            .count()
    }

    /// Euler characteristic `V - E + F`. Equals `2` for closed genus-0 orientable surfaces.
    #[must_use]
    pub fn euler_characteristic(&self, mesh: &EditableMesh) -> i64 {
        let v = mesh.vertices.len() as i64;
        let e = self.edge_classifications.len() as i64;
        let f = mesh.faces.len() as i64;
        v - e + f
    }
}

/// Editable polygon mesh preserving quads/n-gons, creases, smoothing groups, and regions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditableMesh {
    pub vertices: Vec<EditVertex>,
    pub faces: Vec<EditFace>,
    /// Edge crease sharpness in `[0.0, 1.0]` keyed by canonical undirected vertex pair `(min, max)`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub creases: BTreeMap<(u32, u32), f32>,
    pub material_slots: Vec<Option<MaterialId>>,
    pub revision: RevisionId,
}

impl Default for EditableMesh {
    fn default() -> Self {
        Self::empty()
    }
}

impl EditableMesh {
    #[must_use]
    pub fn empty() -> Self {
        Self {
            vertices: Vec::new(),
            faces: Vec::new(),
            creases: BTreeMap::new(),
            material_slots: vec![None],
            revision: RevisionId::ZERO,
        }
    }

    pub fn add_vertex(&mut self, v: EditVertex) -> u32 {
        let idx = self.vertices.len() as u32;
        self.vertices.push(v);
        idx
    }

    pub fn add_face(&mut self, face: EditFace) -> usize {
        let idx = self.faces.len();
        self.faces.push(face);
        idx
    }

    pub fn set_crease(&mut self, a: u32, b: u32, sharpness: f32) {
        self.creases
            .insert(canonical_edge(a, b), sharpness.clamp(0.0, 1.0));
    }

    #[must_use]
    pub fn crease_weight(&self, a: u32, b: u32) -> f32 {
        self.creases
            .get(&canonical_edge(a, b))
            .copied()
            .unwrap_or(0.0)
    }

    #[must_use]
    pub fn build_topology(&self) -> HalfEdgeTopology {
        HalfEdgeTopology::build(self)
    }

    /// Newell's method polygon face normal (robust for non-planar quads and n-gons).
    #[must_use]
    pub fn face_normal(&self, face_idx: usize) -> Vec3 {
        let Some(face) = self.faces.get(face_idx) else {
            return Vec3::Y;
        };
        let k = face.vertices.len();
        if k < 3 {
            return Vec3::Y;
        }
        let mut n = Vec3::ZERO;
        for i in 0..k {
            let p0 = self
                .vertices
                .get(face.vertices[i] as usize)
                .map_or(Vec3::ZERO, |v| v.position);
            let p1 = self
                .vertices
                .get(face.vertices[(i + 1) % k] as usize)
                .map_or(Vec3::ZERO, |v| v.position);
            n.x += (p0.y - p1.y) * (p0.z + p1.z);
            n.y += (p0.z - p1.z) * (p0.x + p1.x);
            n.z += (p0.x - p1.x) * (p0.y + p1.y);
        }
        normalize_safe(n, Vec3::Y)
    }

    #[must_use]
    pub fn face_centroid(&self, face_idx: usize) -> Vec3 {
        let Some(face) = self.faces.get(face_idx) else {
            return Vec3::ZERO;
        };
        if face.vertices.is_empty() {
            return Vec3::ZERO;
        }
        let sum: Vec3 = face
            .vertices
            .iter()
            .filter_map(|&vi| self.vertices.get(vi as usize).map(|v| v.position))
            .sum();
        sum / face.vertices.len() as f32
    }

    /// Construct an `EditableMesh` from a `RenderMesh` preserving UVs, normals, colors, and submeshes.
    #[must_use]
    pub fn from_render_mesh(rm: &RenderMesh) -> Self {
        let vertices = (0..rm.positions.len())
            .map(|i| EditVertex {
                position: rm.positions[i],
                normal: rm.normals.get(i).copied(),
                uv: rm.uvs.get(i).copied().unwrap_or(Vec2::ZERO),
                color: rm.colors.get(i).copied().unwrap_or([1.0, 1.0, 1.0, 1.0]),
            })
            .collect();
        let mut faces = Vec::with_capacity(rm.triangle_count());
        if rm.submeshes.is_empty() {
            for tri in rm.indices.chunks_exact(3) {
                faces.push(EditFace::new(vec![tri[0], tri[1], tri[2]]));
            }
        } else {
            for sub in &rm.submeshes {
                let start = sub.index_offset as usize;
                let end = (start + sub.index_count as usize).min(rm.indices.len());
                for tri in rm.indices[start..end].chunks_exact(3) {
                    faces.push(EditFace {
                        vertices: vec![tri[0], tri[1], tri[2]],
                        material_slot: sub.material_slot,
                        region: sub.region.clone(),
                        smooth_group: 1,
                    });
                }
            }
        }
        Self {
            vertices,
            faces,
            creases: BTreeMap::new(),
            material_slots: rm.material_slots.clone(),
            revision: rm.revision,
        }
    }

    /// Convert into an indexed `RenderMesh`, triangulating n-gons via `earcutr`,
    /// splitting flat vs smooth group normals cleanly, grouping submeshes by `(material_slot, region)`,
    /// and generating orthogonalized tangents.
    #[must_use]
    pub fn to_render_mesh(&self) -> RenderMesh {
        let mut out = RenderMesh {
            material_slots: if self.material_slots.is_empty() {
                vec![None]
            } else {
                self.material_slots.clone()
            },
            revision: self.revision,
            ..RenderMesh::empty()
        };

        // Precompute smooth normals per (vertex_index, smooth_group) for smooth faces.
        let face_normals: Vec<Vec3> = (0..self.faces.len())
            .map(|fi| self.face_normal(fi))
            .collect();
        let mut smooth_accum: HashMap<(u32, u32), Vec3> = HashMap::new();
        for (fi, face) in self.faces.iter().enumerate() {
            if face.smooth_group == 0 {
                continue;
            }
            let fn_dir = face_normals[fi];
            for &vi in &face.vertices {
                *smooth_accum
                    .entry((vi, face.smooth_group))
                    .or_insert(Vec3::ZERO) += fn_dir;
            }
        }

        // Group faces deterministically by (material_slot, region) for compact draw-call submeshes.
        let mut groups: BTreeMap<(u32, String), Vec<usize>> = BTreeMap::new();
        for (fi, face) in self.faces.iter().enumerate() {
            if face.vertices.len() >= 3 {
                groups
                    .entry((face.material_slot, face.region.clone()))
                    .or_default()
                    .push(fi);
            }
        }

        // Reuse smooth vertices keyed by (orig_vert, smooth_group) so indexed buffers stay compact.
        let mut smooth_vert_map: HashMap<(u32, u32), u32> = HashMap::new();

        for ((mat_slot, region), face_indices) in groups {
            let index_offset = out.indices.len() as u32;
            for fi in face_indices {
                let face = &self.faces[fi];
                let fn_dir = face_normals[fi];
                let tris = triangulate_polygon(&self.vertices, &face.vertices, fn_dir);

                let mut flat_vert_map: HashMap<u32, u32> = HashMap::new();
                let mut emit_vertex = |vi: u32,
                                       out: &mut RenderMesh,
                                       smooth_vert_map: &mut HashMap<(u32, u32), u32>|
                 -> u32 {
                    let v = &self.vertices[vi as usize];
                    if face.smooth_group > 0 {
                        if let Some(&existing) = smooth_vert_map.get(&(vi, face.smooth_group)) {
                            return existing;
                        }
                        let norm = v.normal.unwrap_or_else(|| {
                            normalize_safe(
                                smooth_accum
                                    .get(&(vi, face.smooth_group))
                                    .copied()
                                    .unwrap_or(fn_dir),
                                fn_dir,
                            )
                        });
                        let id = out.positions.len() as u32;
                        out.positions.push(v.position);
                        out.normals.push(norm);
                        out.uvs.push(v.uv);
                        out.colors.push(v.color);
                        smooth_vert_map.insert((vi, face.smooth_group), id);
                        id
                    } else {
                        *flat_vert_map.entry(vi).or_insert_with(|| {
                            let id = out.positions.len() as u32;
                            out.positions.push(v.position);
                            out.normals.push(fn_dir);
                            out.uvs.push(v.uv);
                            out.colors.push(v.color);
                            id
                        })
                    }
                };

                for [a, b, c] in tris {
                    let ia = emit_vertex(a, &mut out, &mut smooth_vert_map);
                    let ib = emit_vertex(b, &mut out, &mut smooth_vert_map);
                    let ic = emit_vertex(c, &mut out, &mut smooth_vert_map);
                    out.indices.push(ia);
                    out.indices.push(ib);
                    out.indices.push(ic);
                }
            }
            let index_count = out.indices.len() as u32 - index_offset;
            if index_count > 0 {
                out.submeshes.push(Submesh {
                    index_offset,
                    index_count,
                    material_slot: mat_slot,
                    region,
                });
            }
        }

        out.generate_tangents();
        out
    }
}

#[inline]
#[must_use]
pub fn canonical_edge(a: u32, b: u32) -> (u32, u32) {
    if a < b { (a, b) } else { (b, a) }
}

/// Triangulate a 3D simple polygon into CCW index triples using fast path for tris/quads
/// and `earcutr` projected onto the Newell normal frame for general n-gons.
fn triangulate_polygon(verts: &[EditVertex], poly: &[u32], normal: Vec3) -> Vec<[u32; 3]> {
    let k = poly.len();
    if k < 3 {
        return Vec::new();
    }
    if k == 3 {
        return vec![[poly[0], poly[1], poly[2]]];
    }
    if k == 4 {
        // Choose shorter diagonal for better quad aspect ratio.
        let p0 = verts[poly[0] as usize].position;
        let p1 = verts[poly[1] as usize].position;
        let p2 = verts[poly[2] as usize].position;
        let p3 = verts[poly[3] as usize].position;
        if (p0 - p2).length_squared() <= (p1 - p3).length_squared() {
            return vec![[poly[0], poly[1], poly[2]], [poly[0], poly[2], poly[3]]];
        } else {
            return vec![[poly[0], poly[1], poly[3]], [poly[1], poly[2], poly[3]]];
        }
    }
    let (u_axis, v_axis) = orthonormal_basis(normal);
    let origin = verts[poly[0] as usize].position;
    let mut flat_coords = Vec::with_capacity(k * 2);
    for &vi in poly {
        let rel = verts[vi as usize].position - origin;
        flat_coords.push(rel.dot(u_axis) as f64);
        flat_coords.push(rel.dot(v_axis) as f64);
    }
    match earcutr::earcut(&flat_coords, &[], 2) {
        Ok(tris) if tris.len() >= 3 => tris
            .chunks_exact(3)
            .map(|c| [poly[c[0]], poly[c[1]], poly[c[2]]])
            .collect(),
        _ => (1..k - 1)
            .map(|i| [poly[0], poly[i], poly[i + 1]])
            .collect(),
    }
}
