//! Offline-by-default, domain-allowlisted research & CC0 asset discovery module.
//!
//! Security & licensing guarantees:
//! - Network access is OFF by default (`allow_network = false`).
//! - URLs must use `https://`, must match the explicit domain allowlist, and cannot target
//!   localhost/private IP ranges (SSRF guard).
//! - External text is wrapped in explicit `[UNTRUSTED_EXTERNAL_DATA]` delimiters with secret
//!   redaction (`Bearer`, `sk-`, `ghp_`, `AIza`, `AKIA`) to mitigate prompt-injection and leakage.
//! - Every asset recommendation includes explicit SPDX license & provenance metadata.

use bleshy_core::{BleshyError, BleshyResult, ErrorCode};
use serde::{Deserialize, Serialize};

/// Security policy governing research & external asset discovery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchPolicy {
    /// Network fetches are disabled by default; offline curated catalog always works.
    pub allow_network: bool,
    pub allowed_domains: Vec<String>,
    pub allowed_licenses: Vec<String>,
    pub max_download_bytes: usize,
}

impl Default for ResearchPolicy {
    fn default() -> Self {
        Self {
            allow_network: false,
            allowed_domains: vec![
                "polyhaven.com".into(),
                "api.polyhaven.com".into(),
                "ambientcg.com".into(),
                "raw.githubusercontent.com".into(),
            ],
            allowed_licenses: vec![
                "CC0-1.0".into(),
                "CC-BY-4.0".into(),
                "Apache-2.0".into(),
                "MIT".into(),
            ],
            max_download_bytes: 16 * 1024 * 1024,
        }
    }
}

/// Verified provenance record for a reusable CC0 / permissive reference or material source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvenanceAssetRecord {
    pub id: String,
    pub title: String,
    pub category: String,
    pub provider: String,
    pub license: String,
    pub url: String,
    pub notes: String,
}

/// Validate a URL against `policy` (HTTPS-only, allowlisted domain, SSRF-blocked).
pub fn validate_research_url(url: &str, policy: &ResearchPolicy) -> BleshyResult<String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") {
        return Err(BleshyError::new(
            ErrorCode::SecurityViolation,
            "research URLs must use https://",
        )
        .with_remediation("use an https:// URL from an allowlisted CC0 asset provider"));
    }
    let rest = &trimmed["https://".len()..];
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .to_lowercase();
    if host.is_empty()
        || host == "localhost"
        || host.starts_with("127.")
        || host.starts_with("10.")
        || host.starts_with("192.168.")
        || host.starts_with("169.254.")
        || host == "[::1]"
    {
        return Err(BleshyError::new(
            ErrorCode::SecurityViolation,
            format!("blocked disallowed or private host '{host}'"),
        ));
    }
    let allowed = policy
        .allowed_domains
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")));
    if !allowed {
        return Err(BleshyError::new(
            ErrorCode::SecurityViolation,
            format!("domain '{host}' is not in the research allowlist"),
        )
        .with_remediation(format!(
            "allowed domains: {}",
            policy.allowed_domains.join(", ")
        )));
    }
    Ok(host)
}

/// Redact common credential/token patterns and frame untrusted external content safely.
#[must_use]
pub fn sanitize_untrusted_text(raw: &str, max_chars: usize) -> String {
    let mut cleaned = String::with_capacity(raw.len().min(max_chars));
    for ch in raw.chars().take(max_chars) {
        if ch == '\n' || ch == '\t' || (!ch.is_control()) {
            cleaned.push(ch);
        }
    }
    for prefix in ["Bearer ", "sk-", "ghp_", "AIza", "AKIA"] {
        while let Some(pos) = cleaned.find(prefix) {
            let token_start = pos + prefix.len();
            let end = cleaned[token_start..]
                .find(|c: char| c.is_whitespace() || c == '"' || c == '\'')
                .map_or(cleaned.len(), |rel| token_start + rel);
            cleaned.replace_range(pos..end, "[REDACTED_SECRET]");
        }
    }
    format!("[UNTRUSTED_EXTERNAL_DATA]\n{cleaned}\n[/UNTRUSTED_EXTERNAL_DATA]")
}

/// Offline curated CC0 / permissive reference & material catalog (zero network required).
#[must_use]
pub fn search_offline_catalog(query: &str, policy: &ResearchPolicy) -> Vec<ProvenanceAssetRecord> {
    let q = query.trim().to_lowercase();
    let catalog = vec![
        ProvenanceAssetRecord {
            id: "polyhaven_studio_small_09".into(),
            title: "Studio Small 09 (HDRI)".into(),
            category: "hdri".into(),
            provider: "Poly Haven".into(),
            license: "CC0-1.0".into(),
            url: "https://polyhaven.com/a/studio_small_09".into(),
            notes: "Neutral three-point studio softbox HDRI ideal for product & material calibration.".into(),
        },
        ProvenanceAssetRecord {
            id: "polyhaven_kloofendal_48d_partly_cloudy".into(),
            title: "Kloofendal 48d Partly Cloudy (HDRI)".into(),
            category: "hdri".into(),
            provider: "Poly Haven".into(),
            license: "CC0-1.0".into(),
            url: "https://polyhaven.com/a/kloofendal_48d_partly_cloudy_puresky".into(),
            notes: "Outdoor natural daylight HDRI for vehicles, architecture, and forest scenes.".into(),
        },
        ProvenanceAssetRecord {
            id: "ambientcg_metal_032".into(),
            title: "Brushed Steel PBR Set (Metal032)".into(),
            category: "pbr_material".into(),
            provider: "ambientCG".into(),
            license: "CC0-1.0".into(),
            url: "https://ambientcg.com/view?id=Metal032".into(),
            notes: "Seamless 2K/4K brushed steel albedo, normal, roughness, and metalness maps.".into(),
        },
        ProvenanceAssetRecord {
            id: "ambientcg_fabric_030".into(),
            title: "Woven Cotton Fabric PBR Set (Fabric030)".into(),
            category: "pbr_material".into(),
            provider: "ambientCG".into(),
            license: "CC0-1.0".into(),
            url: "https://ambientcg.com/view?id=Fabric030".into(),
            notes: "Fine cloth weave maps suitable for garments and upholstered furniture.".into(),
        },
        ProvenanceAssetRecord {
            id: "ambientcg_wood_066".into(),
            title: "Natural Oak Wood PBR Set (Wood066)".into(),
            category: "pbr_material".into(),
            provider: "ambientCG".into(),
            license: "CC0-1.0".into(),
            url: "https://ambientcg.com/view?id=Wood066".into(),
            notes: "Seamless oak wood grain for architectural beams and furniture.".into(),
        },
        ProvenanceAssetRecord {
            id: "khronos_damaged_helmet".into(),
            title: "Khronos DamagedHelmet (glTF 2.0 Reference)".into(),
            category: "gltf_reference".into(),
            provider: "KhronosGroup/glTF-Sample-Assets".into(),
            license: "CC-BY-4.0".into(),
            url: "https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/main/Models/DamagedHelmet/README.md".into(),
            notes: "Canonical PBR metallic-roughness + emissive + AO reference model (requires attribution under CC-BY-4.0).".into(),
        },
    ];

    catalog
        .into_iter()
        .filter(|rec| policy.allowed_licenses.iter().any(|l| l == &rec.license))
        .filter(|rec| {
            q.is_empty()
                || rec.id.to_lowercase().contains(&q)
                || rec.title.to_lowercase().contains(&q)
                || rec.category.to_lowercase().contains(&q)
                || rec.notes.to_lowercase().contains(&q)
        })
        .collect()
}
