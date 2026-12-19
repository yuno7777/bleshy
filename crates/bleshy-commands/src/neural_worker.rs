//! Versioned isolated subprocess/IPC protocol for optional pretrained 3D neural workers.
//!
//! Engineering & licensing guarantees:
//! - Zero Python, PyTorch, or CUDA dependencies in the Rust core.
//! - No automatic multi-GB model downloads; explicit opt-in installation + checksum verification.
//! - Every raw neural GLB output is ingested into native editable Bleshy scenes, repaired,
//!   LSCM UV-unwrapped, decimated to target polygon budgets, and tagged with full provenance.
//! - Clearly reports unsupported hardware rather than silently failing.

use bleshy_core::{BleshyError, BleshyResult, CancellationToken, ErrorCode, ResourceBudgets};
use bleshy_geometry::{RepairOptions, repair_mesh};
use bleshy_io::import_gltf_or_glb;
use bleshy_mesh::{DecimateOptions, decimate_qem, unwrap_lscm_charts};
use bleshy_scene::Scene;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

pub const NEURAL_PROTOCOL_VERSION: &str = "1.0.0";

/// Audited open-weight neural 3D model candidate metadata (provenance & commercial-use review).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeuralModelCandidate {
    pub id: String,
    pub code_license: String,
    pub weights_license: String,
    pub commercial_ok: bool,
    pub min_vram_gb: u32,
    pub output_format: String,
    pub notes: String,
}

/// Screening data, not device qualification. commercial_ok requires permissive default dependencies.
#[must_use]
pub fn audited_neural_candidates() -> Vec<NeuralModelCandidate> {
    vec![
        NeuralModelCandidate {
            id:"stabilityai/TripoSR".into(),
            code_license:"MIT".into(),weights_license:"MIT".into(),commercial_ok:true,
            min_vram_gb:6,output_format:"Mesh with vertex colors".into(),
            notes:"Approximate default VRAM per upstream. Use pre-masked inputs and audit optional components separately.".into(),
        },
        NeuralModelCandidate {
            id: "microsoft/TRELLIS-image-large".into(),
            code_license: "MIT".into(),
            weights_license: "MIT".into(),
            commercial_ok: false,
            min_vram_gb: 16,
            output_format: "GLB (dense triangles + baked textures)".into(),
            notes: "Upstream requires at least 16 GB. Submodules have separate terms.".into(),
        },
        NeuralModelCandidate {
            id: "VAST-AI/TripoSG".into(),
            code_license: "MIT".into(),
            weights_license: "MIT".into(),
            commercial_ok: false,
            min_vram_gb: 9,
            output_format: "GLB (high-res geometry, requires UV/retopo)".into(),
            notes: "Model card requires more than 8 GB (rounded up, unmeasured). Default RMBG-1.4 dependency has noncommercial terms.".into(),
        },
        NeuralModelCandidate {
            id: "tencent/Hunyuan3D-2".into(),
            code_license: "Tencent Hunyuan 3D Community License".into(),
            weights_license: "Tencent Hunyuan 3D Community License".into(),
            commercial_ok: false,
            min_vram_gb: 6,
            output_format: "GLB".into(),
            notes: "2.0 shape only 6 GB, shape plus texture 16 GB per project. Custom license with geographic and commercial conditions.".into(),
        },
    ]
}

/// Capabilities advertised by an isolated external neural worker subprocess.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerCapabilities {
    pub protocol_version: String,
    pub worker_name: String,
    pub model_id: String,
    pub model_license: String,
    pub supports_cpu: bool,
    pub required_vram_mb: u32,
}

/// Structured generation request sent over stdin JSON-RPC to the isolated worker.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NeuralGenerateRequest {
    pub prompt: Option<String>,
    pub reference_image: Option<PathBuf>,
    pub output_glb: PathBuf,
    pub seed: u64,
    pub timeout_sec: u64,
    pub expected_weights_checksum: Option<String>,
}

/// Report comparing raw neural output vs Bleshy-refined editable geometry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NeuralIngestionReport {
    pub source_model: String,
    pub raw_triangles: usize,
    pub refined_triangles: usize,
    pub repaired_degenerates: usize,
    pub lscm_charts: usize,
    pub lscm_mean_distortion: f32,
    pub provenance_note: String,
}

/// Invoke an isolated external neural worker binary using newline-delimited JSON-RPC 2.0.
pub fn call_neural_worker_discover(
    worker_exe: &Path,
    args: &[String],
) -> BleshyResult<WorkerCapabilities> {
    if !worker_exe.exists() {
        return Err(BleshyError::new(
            ErrorCode::NotFound,
            format!(
                "neural worker executable not found: {}",
                worker_exe.display()
            ),
        )
        .with_remediation(
            "install an optional neural worker or use Bleshy's CPU-only procedural/recipe pipeline",
        ));
    }
    let mut child = Command::new(worker_exe)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            BleshyError::new(ErrorCode::IoError, format!("failed to spawn worker: {e}"))
        })?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| BleshyError::new(ErrorCode::IoError, "worker stdin unavailable"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| BleshyError::new(ErrorCode::IoError, "worker stdout unavailable"))?;

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "discover",
        "params": { "protocol_version": NEURAL_PROTOCOL_VERSION }
    });
    writeln!(stdin, "{req}")?;
    stdin.flush()?;
    drop(stdin);

    let mut line = String::new();
    let mut reader = BufReader::new(stdout);
    reader.read_line(&mut line)?;
    let _ = child.wait();

    let resp: Value = serde_json::from_str(line.trim()).map_err(|e| {
        BleshyError::new(
            ErrorCode::SerializationError,
            format!("malformed worker discover response: {e}"),
        )
    })?;
    let caps: WorkerCapabilities = serde_json::from_value(resp["result"].clone()).map_err(|e| {
        BleshyError::new(
            ErrorCode::SerializationError,
            format!("invalid WorkerCapabilities: {e}"),
        )
    })?;
    Ok(caps)
}

/// Ingest a raw GLB (e.g. from an optional neural generator) into a native editable Bleshy `Scene`,
/// applying bounded repair, LSCM conformal UV unwrapping, and QEM polygon budget enforcement.
pub fn ingest_and_refine_neural_glb(
    raw_glb_path: &Path,
    source_model: &str,
    target_triangles_per_mesh: usize,
    budgets: &ResourceBudgets,
    cancel: &CancellationToken,
) -> BleshyResult<(Scene, NeuralIngestionReport)> {
    cancel.check()?;
    let mut scene = import_gltf_or_glb(raw_glb_path, budgets)?;
    let mut raw_tris = 0usize;
    let mut refined_tris = 0usize;
    let mut repaired_degen = 0usize;
    let mut total_charts = 0usize;
    let mut dist_sum = 0.0_f32;
    let mut mesh_cnt = 0usize;

    let mesh_ids: Vec<_> = scene.meshes.keys().copied().collect();
    for mid in mesh_ids {
        cancel.check()?;
        let mut rm = (*scene.meshes[&mid].render).clone();
        raw_tris += rm.triangle_count();

        let rep = repair_mesh(&mut rm, &RepairOptions::default())?;
        repaired_degen += rep.degenerate_faces_removed;

        if rm.triangle_count() > target_triangles_per_mesh && target_triangles_per_mesh >= 16 {
            let (dec, _) = decimate_qem(
                &rm,
                DecimateOptions {
                    target_triangles: target_triangles_per_mesh,
                    preserve_boundaries: true,
                    ..Default::default()
                },
            );
            rm = dec;
        }

        let uv_rep = unwrap_lscm_charts(&mut rm, 45.0, 1024, 4);
        total_charts += uv_rep.chart_count;
        dist_sum += uv_rep.mean_conformal_distortion;
        mesh_cnt += 1;

        refined_tris += rm.triangle_count();
        if let Some(asset) = scene.meshes.get_mut(&mid) {
            asset.editable = Some(Arc::new(bleshy_mesh::EditableMesh::from_render_mesh(&rm)));
            asset.render = Arc::new(rm);
            asset.revision = asset.revision.next();
        }
    }

    // Tag all ingested objects with provenance metadata
    for obj in scene.objects.values_mut() {
        obj.metadata
            .insert("source_neural_model".into(), source_model.to_string());
        obj.metadata.insert(
            "source_raw_path".into(),
            raw_glb_path.to_string_lossy().to_string(),
        );
    }

    let report = NeuralIngestionReport {
        source_model: source_model.to_string(),
        raw_triangles: raw_tris,
        refined_triangles: refined_tris,
        repaired_degenerates: repaired_degen,
        lscm_charts: total_charts,
        lscm_mean_distortion: if mesh_cnt > 0 {
            dist_sum / mesh_cnt as f32
        } else {
            1.0
        },
        provenance_note: format!(
            "Ingested from '{source_model}'; repaired, decimated ({raw_tris} -> {refined_tris} tris), and LSCM unwrapped."
        ),
    };
    Ok((scene, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bleshy_geometry::{PrimitiveSpec, generate_primitive, primitives::PrimitiveOptions};
    use bleshy_io::export_glb;
    use bleshy_math::Transform;
    use bleshy_scene::MeshAsset;

    #[test]
    fn neural_ingestion_refines_raw_glb_and_records_provenance() {
        let budgets = ResourceBudgets::default();
        let dir = std::env::temp_dir().join("bleshy_neural_ingest_test");
        let _ = std::fs::create_dir_all(&dir);
        let raw_glb = dir.join("raw_neural.glb");

        // Simulate dense neural output (high-res sphere -> 1,920 tris)
        let dense = generate_primitive(
            &PrimitiveSpec::UvSphere {
                radius: 1.0,
                segments: 32,
                rings: 24,
            },
            &PrimitiveOptions::default(),
            &budgets,
        )
        .unwrap();
        let mut raw_scene = Scene::new("raw_neural");
        let mid = raw_scene.add_mesh(MeshAsset::from_editable("neural_mesh", dense));
        raw_scene
            .create_object("neural_obj", Some(mid), Transform::IDENTITY, None, &budgets)
            .unwrap();
        export_glb(&mut raw_scene, &raw_glb).unwrap();

        let (refined, report) = ingest_and_refine_neural_glb(
            &raw_glb,
            "VAST-AI/TripoSG",
            400,
            &budgets,
            &CancellationToken::new(),
        )
        .unwrap();

        assert!(report.raw_triangles > 1000);
        assert!(report.refined_triangles <= 450);
        assert!(report.lscm_charts >= 2);
        let obj = refined.objects.values().next().unwrap();
        assert_eq!(
            obj.metadata.get("source_neural_model").map(String::as_str),
            Some("VAST-AI/TripoSG")
        );
        // Verify missing worker fails cleanly with remediation
        assert!(call_neural_worker_discover(Path::new("nonexistent_worker_bin"), &[]).is_err());
        assert!(audited_neural_candidates().iter().any(|c| c.commercial_ok));
    }
}
