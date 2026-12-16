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

/// License usability classification for discovered external assets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LicenseDisposition {
    RedistributableCc0,
    AttributionRequired,
    ReferenceOnly,
    RejectedNonCommercial,
}

/// Classify a license string honestly (never equating free download with commercial permission).
#[must_use]
pub fn classify_asset_license(license: &str) -> LicenseDisposition {
    let up = license.trim().to_uppercase();
    if up.contains("CC0") || up == "MIT" || up == "APACHE-2.0" || up == "BSD-3-CLAUSE" {
        LicenseDisposition::RedistributableCc0
    } else if up.contains("CC-BY") && !up.contains("NC") && !up.contains("ND") {
        LicenseDisposition::AttributionRequired
    } else if up.contains("NC") || up.contains("NONCOMMERCIAL") || up.contains("GPL") {
        LicenseDisposition::RejectedNonCommercial
    } else {
        LicenseDisposition::ReferenceOnly
    }
}

/// Content-addressed persistent research cache entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedResearchEntry {
    pub url: String,
    pub url_hash: u64,
    pub license: String,
    pub disposition: LicenseDisposition,
    pub sanitized_excerpt: String,
}

/// Content-addressed disk cache for retrieved research documents and asset metadata.
#[derive(Debug, Clone)]
pub struct ResearchCache {
    pub dir: std::path::PathBuf,
}

impl ResearchCache {
    #[must_use]
    pub fn new(dir: impl Into<std::path::PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn hash_url(url: &str) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in url.as_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
        h
    }

    pub fn put(
        &self,
        url: &str,
        license: &str,
        raw_text: &str,
        policy: &ResearchPolicy,
    ) -> BleshyResult<CachedResearchEntry> {
        validate_research_url(url, policy)?;
        if raw_text.len() > policy.max_download_bytes {
            return Err(BleshyError::new(
                ErrorCode::BudgetExceeded,
                "research payload exceeds max_download_bytes",
            ));
        }
        let url_hash = Self::hash_url(url);
        let entry = CachedResearchEntry {
            url: url.to_string(),
            url_hash,
            license: license.to_string(),
            disposition: classify_asset_license(license),
            sanitized_excerpt: sanitize_untrusted_text(raw_text, 4096),
        };
        std::fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(format!("{url_hash:016x}.json"));
        std::fs::write(path, serde_json::to_string_pretty(&entry)?)?;
        Ok(entry)
    }

    #[must_use]
    pub fn get(&self, url: &str) -> Option<CachedResearchEntry> {
        let path = self.dir.join(format!("{:016x}.json", Self::hash_url(url)));
        let data = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&data).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn research_cache_persists_sanitized_entries_and_classifies_licenses() {
        let policy = ResearchPolicy::default();
        assert_eq!(
            classify_asset_license("CC0-1.0"),
            LicenseDisposition::RedistributableCc0
        );
        assert_eq!(
            classify_asset_license("CC-BY-4.0"),
            LicenseDisposition::AttributionRequired
        );
        assert_eq!(
            classify_asset_license("CC-BY-NC-4.0"),
            LicenseDisposition::RejectedNonCommercial
        );
        assert_eq!(
            classify_asset_license("GPL-3.0"),
            LicenseDisposition::RejectedNonCommercial
        );

        let dir = std::env::temp_dir().join("bleshy_research_cache_test");
        let cache = ResearchCache::new(&dir);
        let url = "https://polyhaven.com/a/studio_small_09";
        let stored = cache
            .put(
                url,
                "CC0-1.0",
                "Studio lighting notes. Token: sk-secret999",
                &policy,
            )
            .unwrap();
        assert!(!stored.sanitized_excerpt.contains("sk-secret999"));
        let loaded = cache.get(url).expect("cache hit");
        assert_eq!(loaded.url_hash, stored.url_hash);
        assert_eq!(loaded.disposition, LicenseDisposition::RedistributableCc0);
    }
}
