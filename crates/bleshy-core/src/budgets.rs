//! Explicit memory, geometry, texture, shader graph, and hierarchy budgets.
//!
//! Enforced across all untrusted asset imports, procedural generators, modifiers,
//! SDF extractors, texture bakers, and agent commands.

use crate::error::{BleshyError, BleshyResult};
use serde::{Deserialize, Serialize};

/// Configurable resource limits preventing unbounded allocation or denial-of-service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceBudgets {
    /// Maximum vertices permitted in a single mesh.
    pub max_vertices: usize,
    /// Maximum triangles permitted in a single mesh.
    pub max_triangles: usize,
    /// Maximum single-operation subdivision level.
    pub max_subdivision_level: u32,
    /// Maximum voxels along any axis of an SDF extraction grid.
    pub max_sdf_resolution: u32,
    /// Maximum total SDF grid cells evaluated in one extraction.
    pub max_sdf_cells: usize,
    /// Maximum texture width or height in pixels.
    pub max_texture_dimension: u32,
    /// Maximum decoded byte size for a single texture (RGBA16F = 8 bytes/px).
    pub max_texture_bytes: usize,
    /// Maximum total scene texture memory budget in bytes.
    pub max_scene_texture_bytes: usize,
    /// Maximum nodes in a procedural MaterialGraph.
    pub max_graph_nodes: usize,
    /// Maximum DAG depth in a procedural MaterialGraph.
    pub max_graph_depth: usize,
    /// Maximum parent-child nesting depth in a Scene graph.
    pub max_scene_depth: usize,
    /// Maximum input file size accepted by asset importers (bytes).
    pub max_import_file_bytes: usize,
    /// Maximum modifier count on a single object.
    pub max_modifiers_per_object: usize,
}

impl Default for ResourceBudgets {
    fn default() -> Self {
        Self {
            max_vertices: 500_000,
            max_triangles: 1_000_000,
            max_subdivision_level: 5,
            max_sdf_resolution: 160,
            max_sdf_cells: 4_096_000,
            max_texture_dimension: 4096,
            max_texture_bytes: 128 * 1024 * 1024, // 128 MiB per texture
            max_scene_texture_bytes: 1024 * 1024 * 1024, // 1 GiB scene textures
            max_graph_nodes: 256,
            max_graph_depth: 32,
            max_scene_depth: 64,
            max_import_file_bytes: 256 * 1024 * 1024, // 256 MiB max asset file
            max_modifiers_per_object: 32,
        }
    }
}

impl ResourceBudgets {
    /// Conservative preset for fast low-spec hardware or untrusted agent sandboxes.
    pub fn conservative() -> Self {
        Self::constrained_8gb()
    }

    /// Constrained 4 GB RAM CPU-only laptop/container profile.
    pub fn constrained_4gb() -> Self {
        Self {
            max_vertices: 80_000,
            max_triangles: 150_000,
            max_subdivision_level: 3,
            max_sdf_resolution: 64,
            max_sdf_cells: 262_144,
            max_texture_dimension: 1024,
            max_texture_bytes: 16 * 1024 * 1024,
            max_scene_texture_bytes: 128 * 1024 * 1024,
            max_graph_nodes: 96,
            max_graph_depth: 16,
            max_scene_depth: 24,
            max_import_file_bytes: 32 * 1024 * 1024,
            max_modifiers_per_object: 12,
        }
    }

    /// Constrained 8 GB RAM CPU-only laptop/container profile.
    pub fn constrained_8gb() -> Self {
        Self {
            max_vertices: 150_000,
            max_triangles: 300_000,
            max_subdivision_level: 3,
            max_sdf_resolution: 96,
            max_sdf_cells: 1_000_000,
            max_texture_dimension: 2048,
            max_texture_bytes: 32 * 1024 * 1024,
            max_scene_texture_bytes: 256 * 1024 * 1024,
            max_graph_nodes: 128,
            max_graph_depth: 24,
            max_scene_depth: 32,
            max_import_file_bytes: 64 * 1024 * 1024,
            max_modifiers_per_object: 16,
        }
    }

    pub fn check_vertices(&self, count: usize) -> BleshyResult<()> {
        if count > self.max_vertices {
            return Err(BleshyError::budget_exceeded(
                format!(
                    "vertex count {} exceeds budget max_vertices ({})",
                    count, self.max_vertices
                ),
                "reduce tessellation/segments or decimate geometry",
            ));
        }
        Ok(())
    }

    pub fn check_triangles(&self, count: usize) -> BleshyResult<()> {
        if count > self.max_triangles {
            return Err(BleshyError::budget_exceeded(
                format!(
                    "triangle count {} exceeds budget max_triangles ({})",
                    count, self.max_triangles
                ),
                "reduce tessellation/subdivision level or apply QEM decimation",
            ));
        }
        Ok(())
    }

    pub fn check_subdivision(&self, current_faces: usize, levels: u32) -> BleshyResult<usize> {
        if levels > self.max_subdivision_level {
            return Err(BleshyError::budget_exceeded(
                format!(
                    "subdivision level {} exceeds budget max_subdivision_level ({})",
                    levels, self.max_subdivision_level
                ),
                format!("use subdivision level <= {}", self.max_subdivision_level),
            ));
        }
        let mut projected = current_faces;
        for _ in 0..levels {
            projected = projected.checked_mul(4).ok_or_else(|| {
                BleshyError::budget_exceeded(
                    "subdivision face count overflowed usize",
                    "lower subdivision level",
                )
            })?;
            // Each quad splits into 2 triangles at render time.
            let projected_tris = projected.saturating_mul(2);
            if projected_tris > self.max_triangles {
                return Err(BleshyError::budget_exceeded(
                    format!(
                        "subdivision level {} would produce ~{} triangles, exceeding max_triangles ({})",
                        levels, projected_tris, self.max_triangles
                    ),
                    "reduce subdivision level or simplify input cage first",
                ));
            }
        }
        Ok(projected)
    }

    pub fn check_sdf_grid(&self, nx: u32, ny: u32, nz: u32) -> BleshyResult<usize> {
        if nx == 0 || ny == 0 || nz == 0 {
            return Err(BleshyError::invalid_param(
                "resolution",
                "SDF resolution dimensions must be >= 1",
            ));
        }
        if nx > self.max_sdf_resolution
            || ny > self.max_sdf_resolution
            || nz > self.max_sdf_resolution
        {
            return Err(BleshyError::budget_exceeded(
                format!(
                    "SDF resolution ({nx}, {ny}, {nz}) exceeds max_sdf_resolution ({})",
                    self.max_sdf_resolution
                ),
                format!("keep each SDF axis <= {}", self.max_sdf_resolution),
            ));
        }
        let cells = (nx as usize)
            .checked_mul(ny as usize)
            .and_then(|v| v.checked_mul(nz as usize))
            .ok_or_else(|| {
                BleshyError::budget_exceeded("SDF grid cell count overflow", "lower SDF resolution")
            })?;
        if cells > self.max_sdf_cells {
            return Err(BleshyError::budget_exceeded(
                format!(
                    "SDF cell count {cells} exceeds max_sdf_cells ({})",
                    self.max_sdf_cells
                ),
                "reduce SDF grid resolution or tighten bounds",
            ));
        }
        Ok(cells)
    }

    pub fn check_texture_dimensions(
        &self,
        width: u32,
        height: u32,
        bytes_per_pixel: usize,
    ) -> BleshyResult<usize> {
        if width == 0 || height == 0 {
            return Err(BleshyError::invalid_param(
                "dimensions",
                "texture width and height must be >= 1",
            ));
        }
        if width > self.max_texture_dimension || height > self.max_texture_dimension {
            return Err(BleshyError::budget_exceeded(
                format!(
                    "texture dimensions {width}x{height} exceed max_texture_dimension ({})",
                    self.max_texture_dimension
                ),
                format!(
                    "resize texture to <= {}x{}",
                    self.max_texture_dimension, self.max_texture_dimension
                ),
            ));
        }
        let total = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(bytes_per_pixel))
            .ok_or_else(|| {
                BleshyError::budget_exceeded("texture byte size overflow", "reduce resolution")
            })?;
        if total > self.max_texture_bytes {
            return Err(BleshyError::budget_exceeded(
                format!(
                    "texture decoded size {total} bytes exceeds max_texture_bytes ({})",
                    self.max_texture_bytes
                ),
                "reduce texture dimensions or bit depth",
            ));
        }
        Ok(total)
    }

    pub fn check_graph_limits(&self, nodes: usize, depth: usize) -> BleshyResult<()> {
        if nodes > self.max_graph_nodes {
            return Err(BleshyError::budget_exceeded(
                format!(
                    "material graph has {nodes} nodes, exceeding max_graph_nodes ({})",
                    self.max_graph_nodes
                ),
                "simplify material graph or bake intermediate layers",
            ));
        }
        if depth > self.max_graph_depth {
            return Err(BleshyError::budget_exceeded(
                format!(
                    "material graph depth {depth} exceeds max_graph_depth ({})",
                    self.max_graph_depth
                ),
                "flatten nested graph operations",
            ));
        }
        Ok(())
    }

    pub fn check_scene_depth(&self, depth: usize) -> BleshyResult<()> {
        if depth > self.max_scene_depth {
            return Err(BleshyError::budget_exceeded(
                format!(
                    "scene hierarchy depth {depth} exceeds max_scene_depth ({})",
                    self.max_scene_depth
                ),
                "flatten deeply nested parent-child hierarchy",
            ));
        }
        Ok(())
    }

    pub fn check_file_size(&self, bytes: usize) -> BleshyResult<()> {
        if bytes > self.max_import_file_bytes {
            return Err(BleshyError::budget_exceeded(
                format!(
                    "file size {bytes} bytes exceeds max_import_file_bytes ({})",
                    self.max_import_file_bytes
                ),
                "reduce asset size or explicitly raise ResourceBudgets::max_import_file_bytes",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorCode;

    #[test]
    fn budgets_reject_unbounded_subdivision_and_textures() {
        let budgets = ResourceBudgets::conservative();
        let err = budgets.check_subdivision(5000, 3).unwrap_err();
        assert_eq!(err.code, ErrorCode::BudgetExceeded);

        let tex_err = budgets.check_texture_dimensions(8192, 8192, 4).unwrap_err();
        assert_eq!(tex_err.code, ErrorCode::BudgetExceeded);

        let sdf_err = budgets.check_sdf_grid(256, 256, 256).unwrap_err();
        assert_eq!(sdf_err.code, ErrorCode::BudgetExceeded);
    }
}
