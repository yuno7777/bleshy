use bleshy_core::{CancellationToken, ResourceBudgets};
use bleshy_geometry::primitives::PrimitiveOptions;
use bleshy_geometry::*;
use bleshy_math::{Aabb, Transform, Vec3};
use bleshy_mesh::{DecimateOptions, decimate_qem};
use bleshy_spatial::MeshBvh;
use criterion::{Criterion, criterion_group, criterion_main};
use std::hint::black_box;

fn bench_geometry_pipeline(c: &mut Criterion) {
    let budgets = ResourceBudgets::default();
    let cancel = CancellationToken::new();

    c.bench_function("primitive_icosphere_subdiv3", |b| {
        b.iter(|| {
            let em = generate_primitive(
                &PrimitiveSpec::Icosphere {
                    radius: 1.0,
                    subdivisions: 3,
                },
                &PrimitiveOptions::default(),
                &budgets,
            )
            .unwrap();
            black_box(em.to_render_mesh())
        })
    });

    let sphere_rm = generate_primitive(
        &PrimitiveSpec::Icosphere {
            radius: 1.0,
            subdivisions: 3,
        },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap()
    .to_render_mesh();

    c.bench_function("bvh_build_1280_tris", |b| {
        b.iter(|| black_box(MeshBvh::build(&sphere_rm.positions, &sphere_rm.indices)))
    });

    c.bench_function("qem_decimate_1280_to_300", |b| {
        b.iter(|| {
            black_box(decimate_qem(
                &sphere_rm,
                DecimateOptions {
                    target_triangles: 300,
                    ..Default::default()
                },
            ))
        })
    });

    let sdf = SdfNode::SmoothUnion {
        a: Box::new(SdfNode::RoundedBox {
            half_extents: Vec3::splat(0.5),
            radius: 0.1,
        }),
        b: Box::new(SdfNode::Transform {
            transform: Transform::from_translation(Vec3::new(0.4, 0.2, 0.0)),
            child: Box::new(SdfNode::Sphere { radius: 0.4 }),
        }),
        k: 0.15,
    };
    let sdf_opts = SdfExtractOptions {
        bounds: Aabb::new(Vec3::splat(-1.1), Vec3::splat(1.1)),
        resolution: [24, 24, 24],
        iso_level: 0.0,
        method: SdfExtractMethod::DualContouring,
    };
    c.bench_function("sdf_dual_contouring_24_cubed", |b| {
        b.iter(|| black_box(extract_sdf_mesh(&sdf, &sdf_opts, &budgets, &cancel).unwrap()))
    });

    let world = Transform::from_euler_deg(
        Vec3::new(1.2, 0.5, -0.8),
        Vec3::new(15.0, 37.0, -8.0),
        Vec3::new(1.3, 0.8, 1.1),
    )
    .to_matrix();
    let axis = Vec3::new(0.6, 0.5, 0.62).normalize();
    c.bench_function("contact_support_extents_sphere", |b| {
        b.iter(|| black_box(support_extents(&sphere_rm.positions, world, axis)))
    });
}

criterion_group!(benches, bench_geometry_pipeline);
criterion_main!(benches);
