#![no_main]
use bleshy_core::ResourceBudgets;
use bleshy_geometry::{BooleanOp, BooleanOptions, execute_boolean};
use bleshy_math::Vec3;
use bleshy_mesh::{EditFace, EditVertex, EditableMesh};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if data.len() < 32 {
        return;
    }
    let mut a = EditableMesh::empty();
    let mut b = EditableMesh::empty();
    let mid = data.len() / 2;
    for (mesh, slice) in [(&mut a, &data[..mid]), (&mut b, &data[mid..])] {
        for chunk in slice.chunks_exact(3).take(12) {
            mesh.add_vertex(EditVertex::new(Vec3::new(
                (chunk[0] as f32 / 127.5) - 1.0,
                (chunk[1] as f32 / 127.5) - 1.0,
                (chunk[2] as f32 / 127.5) - 1.0,
            )));
        }
        let n = mesh.vertices.len() as u32;
        if n >= 3 {
            for tri in slice.chunks_exact(3).take(8) {
                mesh.add_face(EditFace::new(vec![
                    tri[0] as u32 % n,
                    tri[1] as u32 % n,
                    tri[2] as u32 % n,
                ]));
            }
        }
    }
    let op = match data[0] % 3 {
        0 => BooleanOp::Union,
        1 => BooleanOp::Difference,
        _ => BooleanOp::Intersection,
    };
    let _ = execute_boolean(
        &a,
        &b,
        op,
        BooleanOptions {
            allow_sdf_fallback: false,
            ..Default::default()
        },
        &ResourceBudgets::conservative(),
    );
});
