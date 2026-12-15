use bleshy_math::{Ray, Vec3, closest_point_on_triangle, delta_e_2000, linear_rgb_to_lab};
use criterion::{Criterion, criterion_group, criterion_main};
use std::hint::black_box;

fn bench_math_primitives(c: &mut Criterion) {
    let a = Vec3::new(-1.0, 0.0, 0.0);
    let b = Vec3::new(1.0, 0.0, 0.0);
    let v_c = Vec3::new(0.0, 1.5, 0.0);
    let ray = Ray::new(Vec3::new(0.1, 0.3, 3.0), Vec3::NEG_Z);

    c.bench_function("ray_triangle_intersect", |bencher| {
        bencher.iter(|| {
            black_box(ray.intersect_triangle(
                black_box(a),
                black_box(b),
                black_box(v_c),
                0.0,
                100.0,
                true,
            ))
        })
    });

    c.bench_function("closest_point_triangle", |bencher| {
        bencher.iter(|| {
            black_box(closest_point_on_triangle(
                black_box(Vec3::new(0.2, 0.4, 2.0)),
                black_box(a),
                black_box(b),
                black_box(v_c),
            ))
        })
    });

    let lab1 = linear_rgb_to_lab(0.1, 0.2, 0.4);
    let lab2 = linear_rgb_to_lab(0.15, 0.25, 0.45);
    c.bench_function("ciede2000", |bencher| {
        bencher.iter(|| black_box(delta_e_2000(black_box(lab1), black_box(lab2))))
    });
}

criterion_group!(benches, bench_math_primitives);
criterion_main!(benches);
