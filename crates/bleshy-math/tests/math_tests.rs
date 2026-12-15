use bleshy_math::*;
use proptest::prelude::*;

#[test]
fn srgb_linear_roundtrip_and_delta_e() {
    for v in 0..=255u8 {
        let s = v as f32 / 255.0;
        let lin = srgb_to_linear(s);
        let back = linear_to_srgb(lin);
        assert!((s - back).abs() < 1e-5, "failed at {v}: {s} vs {back}");
    }
    let c = LinearColor::from_hex("#24262B").unwrap();
    let hex_back = c.to_srgb_u8().to_hex();
    assert_eq!(hex_back, "#24262B");
    let lab = c.to_lab();
    assert!(delta_e_2000(lab, lab) < 1e-5);
    let lighter = LinearColor::from_hex("#686B73").unwrap().to_lab();
    assert!(delta_e_2000(lab, lighter) > 15.0);
}

#[test]
fn ray_triangle_and_closest_point_exactness() {
    let a = Vec3::new(0.0, 0.0, 0.0);
    let b = Vec3::new(1.0, 0.0, 0.0);
    let c = Vec3::new(0.0, 1.0, 0.0);
    let ray = Ray::new(Vec3::new(0.25, 0.25, 2.0), Vec3::NEG_Z);
    let hit = ray
        .intersect_triangle(a, b, c, 0.0, 100.0, true)
        .expect("hit");
    assert!((hit.t - 2.0).abs() < 1e-5);
    assert!((hit.point - Vec3::new(0.25, 0.25, 0.0)).length() < 1e-5);

    let (cp, bary) = closest_point_on_triangle(Vec3::new(0.25, 0.25, 5.0), a, b, c);
    assert!((cp - Vec3::new(0.25, 0.25, 0.0)).length() < 1e-5);
    assert!((bary.x + bary.y + bary.z - 1.0).abs() < 1e-5);
}

#[test]
fn frustum_culling_wgpu_depth() {
    let view = look_at_rh(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, Vec3::Y);
    let proj = perspective_rh(60.0_f32.to_radians(), 1.0, 0.1, 100.0);
    let frustum = Frustum::from_view_proj(proj * view);
    let inside = Aabb::new(Vec3::splat(-0.5), Vec3::splat(0.5));
    let behind = Aabb::new(Vec3::new(-1.0, -1.0, 10.0), Vec3::new(1.0, 1.0, 12.0));
    assert!(frustum.intersects_aabb(&inside));
    assert!(!frustum.intersects_aabb(&behind));
}

#[test]
fn transform_inverse_and_non_uniform_normals() {
    let tf = Transform::from_euler_deg(
        Vec3::new(2.0, -3.0, 1.5),
        Vec3::new(30.0, 45.0, 15.0),
        Vec3::new(2.0, 0.5, 1.0),
    );
    let inv_mat = tf.try_inverse_matrix().expect("invertible");
    let p = Vec3::new(1.2, -0.7, 3.4);
    let world_p = tf.transform_point(p);
    let roundtrip = tf.inverse_transform_point(world_p).unwrap();
    assert!((p - roundtrip).length() < 1e-4);
    assert!((p - inv_mat.transform_point3(world_p)).length() < 1e-4);

    // Uniform scale TRS inverse roundtrip
    let rigid = Transform::from_euler_deg(
        Vec3::new(2.0, -3.0, 1.5),
        Vec3::new(30.0, 45.0, 15.0),
        Vec3::splat(2.0),
    );
    let inv_rigid = rigid.try_inverse().unwrap();
    assert!((p - inv_rigid.transform_point(rigid.transform_point(p))).length() < 1e-4);

    // Non-uniform scale preserves perpendicularity between transformed tangent and normal.
    let n = Vec3::new(1.0, 1.0, 0.0).normalize();
    let t = Vec3::new(-1.0, 1.0, 0.0).normalize();
    let n_w = tf.transform_normal(n);
    let t_w = tf.transform_vector(t).normalize();
    assert!(n_w.dot(t_w).abs() < 1e-5);

    // Singular scale must fail cleanly.
    let singular = Transform::from_scale(Vec3::new(1.0, 0.0, 1.0));
    assert!(singular.try_inverse().is_err());
}

proptest! {
    #[test]
    fn orient2d_antisymmetric(
        ax in -1000.0f64..1000.0, ay in -1000.0f64..1000.0,
        bx in -1000.0f64..1000.0, by in -1000.0f64..1000.0,
        cx in -1000.0f64..1000.0, cy in -1000.0f64..1000.0,
    ) {
        let a = DVec2::new(ax, ay);
        let b = DVec2::new(bx, by);
        let c = DVec2::new(cx, cy);
        let o1 = orient_2d(a, b, c);
        let o2 = orient_2d(a, c, b);
        if o1 == 0.0 {
            prop_assert_eq!(o2, 0.0);
        } else {
            prop_assert_eq!(o1.signum(), (-o2).signum());
            prop_assert!((o1 + o2).abs() <= 1e-9 * o1.abs().max(1.0));
        }
    }

    #[test]
    fn orthonormal_basis_is_unit_and_right_handed(
        nx in -10.0f32..10.0, ny in -10.0f32..10.0, nz in -10.0f32..10.0
    ) {
        let v = Vec3::new(nx, ny, nz);
        prop_assume!(v.length_squared() > 1e-4);
        let n = v.normalize();
        let (t, b) = orthonormal_basis(n);
        prop_assert!((t.length() - 1.0).abs() < 1e-5);
        prop_assert!((b.length() - 1.0).abs() < 1e-5);
        prop_assert!(t.dot(n).abs() < 1e-5);
        prop_assert!(b.dot(n).abs() < 1e-5);
        prop_assert!(t.dot(b).abs() < 1e-5);
        prop_assert!(t.cross(b).dot(n) > 0.999);
    }
}
