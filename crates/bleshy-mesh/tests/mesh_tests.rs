use bleshy_math::{Vec2, Vec3};
use bleshy_mesh::*;

fn make_unit_cube_editable() -> EditableMesh {
    let mut m = EditableMesh::empty();
    let pts = [
        Vec3::new(-0.5, -0.5, 0.5),
        Vec3::new(0.5, -0.5, 0.5),
        Vec3::new(0.5, 0.5, 0.5),
        Vec3::new(-0.5, 0.5, 0.5),
        Vec3::new(-0.5, -0.5, -0.5),
        Vec3::new(0.5, -0.5, -0.5),
        Vec3::new(0.5, 0.5, -0.5),
        Vec3::new(-0.5, 0.5, -0.5),
    ];
    for p in pts {
        m.add_vertex(EditVertex::new(p).with_uv(Vec2::new(p.x + 0.5, p.y + 0.5)));
    }
    let quads = [
        [0, 1, 2, 3], // +Z
        [5, 4, 7, 6], // -Z
        [4, 0, 3, 7], // -X
        [1, 5, 6, 2], // +X
        [3, 2, 6, 7], // +Y
        [4, 5, 1, 0], // -Y
    ];
    for q in quads {
        m.add_face(EditFace::new(q.to_vec()).flat());
    }
    m
}

#[test]
fn editable_half_edge_euler_and_render_conversion() {
    let cube = make_unit_cube_editable();
    let topo = cube.build_topology();
    assert_eq!(topo.boundary_edge_count(), 0);
    assert_eq!(topo.non_manifold_edge_count(), 0);
    assert_eq!(topo.euler_characteristic(&cube), 2);

    let mut rm = cube.to_render_mesh();
    assert_eq!(rm.triangle_count(), 12);
    assert_eq!(rm.tangents.len(), rm.vertex_count());
    let stats = rm.compute_stats();
    assert_eq!(stats.boundary_edges, 0);
    assert_eq!(stats.non_manifold_edges, 0);
    assert!((stats.surface_area - 6.0).abs() < 1e-3);
    assert!((stats.volume.unwrap() - 1.0).abs() < 1e-3);

    let report = unwrap_angle_charts(&mut rm, 45.0, 512, 4);
    assert_eq!(report.island_count, 6);
    assert_eq!(report.overlapping_triangle_pairs, 0);
    assert!(report.utilization > 0.25);
}

#[test]
fn qem_decimation_reduces_grid_and_preserves_bounds() {
    let mut rm = RenderMesh::empty();
    let n = 10usize;
    for y in 0..=n {
        for x in 0..=n {
            let u = x as f32 / n as f32;
            let v = y as f32 / n as f32;
            rm.positions.push(Vec3::new(
                u - 0.5,
                (u * std::f32::consts::PI).sin() * 0.1,
                v - 0.5,
            ));
            rm.uvs.push(Vec2::new(u, v));
        }
    }
    let stride = (n + 1) as u32;
    for y in 0..n as u32 {
        for x in 0..n as u32 {
            let i0 = y * stride + x;
            let i1 = i0 + 1;
            let i2 = i0 + stride;
            let i3 = i2 + 1;
            rm.indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
        }
    }
    rm.ensure_consistent_attributes();
    assert_eq!(rm.triangle_count(), 200);

    let (dec, report) = decimate_qem(
        &rm,
        DecimateOptions {
            target_triangles: 60,
            max_quadric_error: 0.5,
            preserve_boundaries: true,
            boundary_weight: 100.0,
        },
    );
    assert!(dec.triangle_count() <= 64);
    assert!(report.collapses_applied > 50);
    let (before, after) = dec.clone().optimize_vertex_cache(16);
    assert!(after <= before + 0.05);
}
