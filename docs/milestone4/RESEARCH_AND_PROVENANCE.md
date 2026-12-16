# Bleshy Milestone IV — Research, Visual Audit & Provenance

**Date:** 2026-12-16  
**Audited Baseline:** Commit `e91001f` (Milestone III — 81/81 `--release` tests passing, 14 crates, `#![forbid(unsafe_code)]`)  
**Hardware:** 13th Gen Intel Core i7-13620H, 16 GB RAM, NVIDIA GeForce RTX 4060 Laptop (8 GB VRAM), Windows 11, Rust 1.98.1

---

## 1. Phase 0 Visual & Technical Audit (Actual Render Findings)

Direct visual inspection of Milestone III baseline renders (`out/m3_baseline/assets/*/hero.png`) identified four concrete artistic and engineering defects that automated triangle/manifold metrics did not catch:

1. **Over-Strong Normal Maps & UV Stretching:**
   - `03_advanced_helmet`, `02_full_body_character`, `01_anime_bust`, and `07_organic_creature` used `normal_strength = 1.0..1.4` on coarse procedural noise/weave textures, turning smooth painted ceramic and tailored wool cloth into rough crumpled stucco.
   - `07_organic_creature` used planar UV projection on an SDF-extracted dragon body, producing visible horizontal streaking across the chest and snout.
2. **Component Penetration & Missing Attachment Constraints:**
   - `01_anime_bust`: Eyeballs were recessed too far behind the head mesh so only an upper lash line poked through; irises and sclera were invisible in the hero render.
   - `02_full_body_character`: Hair clumps left a visible bald spot on the crown because no scalp base cap or parting growth field was generated; coat shoulders flared into detached boxy cylinders.
   - `03_advanced_helmet`: The outer shell sphere swallowed the wrap-around visor geometry, leaving only a small brown oval opening on a bumpy white sphere.
3. **Washed-Out Toon Skin & Flat Lighting Separation:**
   - In `01_anime_bust`, `ShadingModel::Toon` summed key light + ambient + rim light above `1.0` across the face, washing out skin tones to near-white and hiding nose/cheek/lip relief.
4. **Disconnected Engine Capabilities:**
   - Milestone III implemented sculpting brushes, FFD lattice, anatomical head/hand, hair clumps/cards, cloth drape, and quad retopology inside `bleshy-geometry`, but had not yet exposed them as first-class `Command` variants, pipe-DSL stages, or MCP tool actions.

---

## 2. Technical Literature & Clean-Room Research Provenance

All Milestone IV algorithms are original Apache-2.0 Rust implementations derived from public mathematical literature and specifications (zero GPL source copying, translation, or linking from Sculta or Blender):

1. **Facial & Anatomical Proportions:** Classical Loomis / Bridgman / stylized anime canon landmark ratios (8-head heroic / 6.5-head stylized adult proportions; eye-line at 48–50% head height, inter-ocular distance ≈ 1 eye width, nose base at 35%, lip line at 24–26%, ear span aligned from brow ridge to nose base).
2. **Constraint Solving & Attachment Frames:** Projected Gauss-Seidel / iterative damped coordinate projection for inequality/equality spatial constraints (ground contact $y_{\min} = 0$, parent-socket attachment $\mathbf{p}_{\text{child}} = \mathbf{T}_{\text{parent}} \mathbf{s}$, minimum clearance & non-penetration push-out, bilateral X-symmetry, and minimum wall thickness) with deterministic iteration caps and rollback on divergence.
3. **Pattern-Based Cloth Draping:** Position-Based Dynamics (Müller et al., *Position Based Dynamics*, VRIPHYS 2006) stretch + bending + sphere/capsule body-collision projection with pinned shoulder/waist seam anchors.
4. **Hair Clump Hierarchy:** Yuksel et al. (*Hair Meshes*, SIGGRAPH 2009) & stylized clump-guide ribbon/tube lofting over a scalp cap with radial head-sphere collision clearance.
5. **Surface-Error-Bounded Simplification:** Garland & Heckbert (*Surface Simplification Using Quadric Error Metrics*, SIGGRAPH 1997) augmented with sampled one-sided & symmetric point-to-surface RMS/Hausdorff error estimation via `MeshBvh::closest_point`.
6. **HDRI Equirectangular IBL & Runtime Shader Graphs:** Standard spherical equirectangular mapping $(u, v) = (\frac{\text{atan2}(d_z, d_x)}{2\pi} + 0.5, \frac{\arccos(d_y)}{\pi})$ with multi-lobe diffuse irradiance & GGX roughness-modulated specular sampling, plus validated `naga` WGSL compilation into cached `wgpu::RenderPipeline`s.
7. **Asset & Reference Provenance Policy:** Poly Haven (CC0-1.0), ambientCG (CC0-1.0), Kenney (CC0-1.0), and individually verified Khronos glTF-Sample-Assets (CC0 / CC-BY-4.0 with explicit attribution). No noncommercial, ripped, or unclearly licensed assets bundled.

---

## 3. Held-Out Evaluation Set (Locked Before Tuning)

To prevent overfitting to the 10 Milestone I.5 stress assets, the following 10 **unfamiliar held-out designs** (combined with the 10 upgraded original assets = **20 total benchmark assets**) are locked before Phase 2–7 implementation:
1. `11_heldout_stylised_knight_bust` — Adult male stylized portrait with angular jaw, scar/brow asymmetry, swept-back short hair, and layered pauldrons.
2. `12_heldout_cyberpunk_courier` — Full-body stylized adult character with layered hooded trench coat, articulated hands, and backpack.
3. `13_heldout_ceramic_tea_set` — Curved revolved teapot, spout, handle, lid, cups, and wooden tray (hard-surface + attachment precision).
4. `14_heldout_vintage_camera` — Multi-material rangefinder camera with knurled dials, recessed lens glass, strap lugs, and leatherette grip.
5. `15_heldout_pagoda_shrine` — Multi-tier architectural grammar structure with curved eaves, timber columns, stone plinth, and steps.
6. `16_heldout_bonsai_pine` — Recursive vegetation grammar twisted trunk, layered foliage pads, and glazed ceramic pot.
7. `17_heldout_alpine_boulder_outcrop` — Erosion-sculpted rocky outcrop with stratified cliff faces, moss cap, and small pines.
8. `18_heldout_mecha_drone` — Symmetric hard-surface quad-rotor utility drone with vents, bevelled chassis, camera gimbal, and fasteners.
9. `19_heldout_amphibian_spirit` — Stylized non-dragon organic creature with smooth blended SDF torso, crest, webbed limbs, and glossy eyes.
10. `20_heldout_art_deco_lamp` — Architectural/product brass + frosted glass tiered desk lamp with curved arm and base switch.

---

## 4. Phase 8 Opt-In HTTPS Research Security & License Verification

- **Offline by Default:** `NetworkResearchPolicy::default()` sets `allow_network = false`. Any request made without explicit opt-in fails immediately with an error and performs zero DNS or network calls.
- **SSRF Hardening (`crates/bleshy-commands/src/research.rs`):**
  - Enforces `https://` scheme only and explicit allowlisted host domains (`api.polyhaven.com`, `dl.polyhaven.org`, `ambientcg.com`, `raw.githubusercontent.com`, `kenney.nl`).
  - Pre-connect DNS resolution via `std::net::ToSocketAddrs` rejects all resolved loopback (`127.0.0.0/8`, `::1`), RFC1918 private (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`), link-local/cloud metadata (`169.254.0.0/16`, `fe80::/10`), CGNAT (`100.64.0.0/10`), ULA (`fc00::/7`), and unspecified/broadcast addresses via `is_private_or_loopback_ip`.
  - Disables HTTP redirects (`--max-redirs 0`), enforces hard response byte caps (`--max-filesize`, default 1 MiB) and timeouts (8 s).
  - Unit-tested (`opt_in_https_fetch_enforces_offline_default_and_ssrf_ip_guards`).
- **License & Clean-Room Audit:** Zero GPL/AGPL/LGPL dependencies in `Cargo.lock`; `#![forbid(unsafe_code)]` enforced across all 14 workspace crates; all procedural assets and textures generated natively with Apache-2.0 Rust code.
