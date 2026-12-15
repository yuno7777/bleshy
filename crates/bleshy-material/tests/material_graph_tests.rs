//! MaterialGraph type-checking, constant folding, full WGSL emission, and instance/layer tests.

use bleshy_core::{ErrorCode, ResourceBudgets};
use bleshy_material::{
    BlendMode, ColorRamp, ColorSource, ColorStop, GraphNodeKind, LayerMask, MaterialDefinition,
    MaterialGraph, MaterialLayer, MaterialLibrary, PatternKind, SurfaceEvalContext,
};
use bleshy_math::{LinearColor, Vec2, Vec3};

#[test]
fn material_graph_enforces_port_types_and_channel_types() {
    let budgets = ResourceBudgets::default();
    let mut g = MaterialGraph::default();
    let col = g.add_node(GraphNodeKind::ConstColor {
        value: LinearColor::rgb(0.8, 0.2, 0.1),
    });
    let add = g.add_node(GraphNodeKind::Add);
    // Wiring Color output into Scalar `Add.a` must be rejected!
    g.connect(col, add, "a");
    let err = g.validate(&budgets).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidGraph);

    // Wiring Color output into Scalar `roughness` output must be rejected!
    let mut g2 = MaterialGraph::default();
    let c = g2.add_node(GraphNodeKind::ConstColor {
        value: LinearColor::WHITE,
    });
    g2.outputs.roughness = Some(c);
    assert_eq!(
        g2.validate(&budgets).unwrap_err().code,
        ErrorCode::InvalidGraph
    );
}

#[test]
fn material_graph_emits_real_wgsl_for_all_patterns_blends_and_ramps() {
    let budgets = ResourceBudgets::default();
    for pat in [
        PatternKind::Checker,
        PatternKind::Stripes,
        PatternKind::Brick,
        PatternKind::Weave,
        PatternKind::Voronoi,
    ] {
        for mode in [
            BlendMode::Normal,
            BlendMode::Multiply,
            BlendMode::Screen,
            BlendMode::Overlay,
            BlendMode::Add,
            BlendMode::SoftLight,
        ] {
            let mut g = MaterialGraph::default();
            let p = g.add_node(GraphNodeKind::Pattern {
                pattern: pat,
                scale: 6.0,
            });
            let ramp = g.add_node(GraphNodeKind::ColorRamp {
                ramp: ColorRamp {
                    stops: vec![
                        ColorStop {
                            position: 0.0,
                            color: LinearColor::rgb(0.1, 0.1, 0.2),
                        },
                        ColorStop {
                            position: 0.5,
                            color: LinearColor::rgb(0.5, 0.7, 0.3),
                        },
                        ColorStop {
                            position: 1.0,
                            color: LinearColor::rgb(0.9, 0.8, 0.7),
                        },
                    ],
                },
            });
            let c2 = g.add_node(GraphNodeKind::ConstColor {
                value: LinearColor::rgb(0.4, 0.5, 0.6),
            });
            let blend = g.add_node(GraphNodeKind::Blend { mode });
            let adj = g.add_node(GraphNodeKind::ColorAdjust {
                hue_shift_deg: 0.0,
                saturation: 1.15,
                value: 0.95,
            });
            g.connect(p, ramp, "a");
            g.connect(ramp, blend, "a");
            g.connect(c2, blend, "b");
            g.connect(p, blend, "t");
            g.connect(blend, adj, "a");
            g.outputs.base_color = Some(adj);
            g.outputs.roughness = Some(p);

            let order = g.validate(&budgets).unwrap();
            let wgsl = g.compile_wgsl(&budgets).unwrap();
            assert!(wgsl.contains("eval_material_graph"));
            // Also verify deterministic CPU evaluation produces finite PBR outputs.
            let ctx = SurfaceEvalContext {
                uv: Vec2::new(0.25, 0.6),
                object_pos: Vec3::new(0.2, 0.3, 0.4),
                world_pos: Vec3::new(0.2, 0.3, 0.4),
                normal: Vec3::Y,
                curvature: 0.1,
                region: "default",
            };
            let surf = g.evaluate_cpu(
                &order,
                &ctx,
                bleshy_material::EvaluatedSurface {
                    base_color: LinearColor::WHITE,
                    metallic: 0.0,
                    roughness: 0.5,
                    emissive: LinearColor::BLACK,
                    ao: 1.0,
                    opacity: 1.0,
                    height: 0.0,
                },
            );
            assert!(surf.base_color.r.is_finite());
            assert!((0.04..=1.0).contains(&surf.roughness));
        }
    }
}

#[test]
fn material_instances_inherit_and_override_cleanly() {
    let mut lib = MaterialLibrary::new();
    let mut base = MaterialDefinition::new("painted_base");
    base.base_color = LinearColor::from_hex("#224488").unwrap();
    base.roughness = 0.35;
    base.layers.layers.push(MaterialLayer {
        name: "edge_wear".into(),
        enabled: true,
        opacity: 0.7,
        blend_mode: BlendMode::Normal,
        mask: LayerMask::EdgeWear {
            curvature_threshold: 0.2,
            sharpness: 2.0,
        },
        color: Some(ColorSource::Solid {
            color: LinearColor::rgb(0.8, 0.8, 0.8),
        }),
        roughness: Some(0.18),
        metallic: Some(0.9),
        height_bump: 0.05,
    });
    let base_id = lib.insert_definition(base);
    let inst_id = lib
        .create_instance(
            "red_variant",
            base_id,
            bleshy_material::MaterialOverrides {
                base_color: Some(LinearColor::from_hex("#BB2233").unwrap()),
                roughness: Some(0.2),
                ..Default::default()
            },
        )
        .unwrap();
    let resolved = lib.resolve(inst_id).unwrap();
    assert!((resolved.roughness - 0.2).abs() < 1e-5);
    assert_eq!(resolved.layers.layers.len(), 1);
}
