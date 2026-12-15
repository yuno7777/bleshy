//! Milestone I.5 Section 14: Self-Contained Local Visual Inspection Gallery (`out/validation/gallery/index.html`).
//!
//! Zero external CDN, zero web server required — open directly from disk (`file:///...`).
//! Features: monochrome obsidian/grey/white engineering UI, 10 stress-test assets with view switcher
//! & interactive before/after comparison slider (Hero vs Wireframe / Normals / Depth), click-to-zoom
//! lightbox, full-resolution file links, 41-material shading lab, 5 reference comparisons,
//! polygon efficiency grids, release benchmark tables, and honest limitation notes.

use bleshy_core::BleshyResult;
use serde_json::Value;
use std::path::Path;

fn read_json_or_null(path: &Path) -> Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(Value::Null)
}

/// Generate the standalone HTML inspection gallery at `out_html` from JSON outputs under `out_root`.
pub fn generate_html_gallery(out_root: &Path, out_html: &Path) -> BleshyResult<()> {
    let assets_data = read_json_or_null(&out_root.join("reports/assets_summary.json"));
    let materials_data = read_json_or_null(&out_root.join("materials/material_lab_report.json"));
    let refs_data = read_json_or_null(&out_root.join("reference_comparisons/summary.json"));
    let polys_data = read_json_or_null(&out_root.join("polygon_comparisons/summary.json"));
    let bench_data = read_json_or_null(&out_root.join("benchmarks/benchmarks_full.json"));
    let usability_data = read_json_or_null(&out_root.join("reports/agent_usability.json"));

    let payload = serde_json::json!({
        "assets": assets_data,
        "materials": materials_data,
        "references": refs_data,
        "polygons": polys_data,
        "benchmarks": bench_data,
        "usability": usability_data,
    });
    // Safely escape `</script>` inside embedded JSON
    let payload_str = serde_json::to_string(&payload)?.replace("</", "<\\/");

    let html = format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Bleshy — Milestone I.5 Validation & Inspection Gallery</title>
<style>
  :root {{
    --bg: #0a0a0c;
    --panel: #111114;
    --panel-2: #17171c;
    --border: #26262d;
    --border-hi: #3f3f4a;
    --text: #f2f2f5;
    --muted: #9393a1;
    --dim: #636370;
    --accent: #ffffff;
    --ok: #a6e3b6;
    --warn: #e6c982;
    --bad: #e38e96;
    --mono: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    --sans: -apple-system, BlinkMacSystemFont, "Segoe UI", Inter, Roboto, sans-serif;
  }}
  * {{ box-sizing: border-box; }}
  body {{
    margin: 0; background: var(--bg); color: var(--text);
    font-family: var(--sans); font-size: 14px; line-height: 1.55;
  }}
  header {{
    position: sticky; top: 0; z-index: 40;
    background: rgba(10,10,12,0.92); backdrop-filter: blur(10px);
    border-bottom: 1px solid var(--border);
    padding: 14px 28px; display: flex; align-items: center; justify-content: space-between; gap: 16px;
    flex-wrap: wrap;
  }}
  .brand {{ display: flex; align-items: center; gap: 12px; }}
  .brand-mark {{
    width: 26px; height: 26px; border-radius: 6px;
    border: 1px solid var(--border-hi); background: #18181d;
    display: grid; place-items: center; font-weight: 700; font-size: 13px; color: #fff;
  }}
  .brand h1 {{ margin: 0; font-size: 15px; font-weight: 600; letter-spacing: -0.01em; }}
  .brand span {{ color: var(--muted); font-size: 12px; font-weight: 400; margin-left: 8px; }}
  nav {{ display: flex; gap: 6px; flex-wrap: wrap; }}
  nav button {{
    background: transparent; color: var(--muted); border: 1px solid transparent;
    padding: 6px 12px; border-radius: 6px; cursor: pointer; font-size: 13px; font-weight: 500;
    transition: all 0.12s ease;
  }}
  nav button:hover {{ color: var(--text); background: var(--panel-2); }}
  nav button.active {{ color: #0a0a0c; background: var(--accent); border-color: var(--accent); }}
  main {{ max-width: 1440px; margin: 0 auto; padding: 28px; }}
  .section {{ display: none; }}
  .section.active {{ display: block; }}
  h2 {{ margin: 0 0 6px; font-size: 22px; font-weight: 600; letter-spacing: -0.02em; }}
  .lead {{ color: var(--muted); margin: 0 0 22px; max-width: 820px; }}
  .kpi-grid {{
    display: grid; grid-template-columns: repeat(auto-fit, minmax(210px, 1fr)); gap: 12px; margin-bottom: 24px;
  }}
  .kpi {{
    background: var(--panel); border: 1px solid var(--border); border-radius: 10px; padding: 16px;
  }}
  .kpi .k {{ color: var(--muted); font-size: 11px; text-transform: uppercase; letter-spacing: 0.06em; }}
  .kpi .v {{ font-size: 24px; font-weight: 600; margin-top: 4px; font-variant-numeric: tabular-nums; }}
  .kpi .s {{ color: var(--dim); font-size: 12px; margin-top: 4px; }}
  .card {{
    background: var(--panel); border: 1px solid var(--border); border-radius: 12px;
    padding: 20px; margin-bottom: 20px;
  }}
  .asset-picker {{ display: flex; gap: 8px; flex-wrap: wrap; margin-bottom: 18px; }}
  .asset-pill {{
    background: var(--panel); border: 1px solid var(--border); color: var(--muted);
    padding: 7px 12px; border-radius: 8px; cursor: pointer; font-size: 12px; font-weight: 500;
  }}
  .asset-pill:hover {{ border-color: var(--border-hi); color: var(--text); }}
  .asset-pill.active {{ background: #fff; color: #0a0a0c; border-color: #fff; }}
  .viewer-grid {{ display: grid; grid-template-columns: 1.55fr 1fr; gap: 20px; align-items: start; }}
  @media (max-width: 1020px) {{ .viewer-grid {{ grid-template-columns: 1fr; }} }}
  .stage-box {{
    background: #060608; border: 1px solid var(--border); border-radius: 10px; overflow: hidden; position: relative;
  }}
  .stage-box img {{ width: 100%; display: block; cursor: zoom-in; }}
  .view-tabs {{ display: flex; gap: 6px; flex-wrap: wrap; margin: 12px 0; }}
  .view-tab {{
    background: var(--panel-2); border: 1px solid var(--border); color: var(--muted);
    padding: 5px 10px; border-radius: 6px; font-size: 12px; cursor: pointer;
  }}
  .view-tab.active {{ color: #fff; border-color: #fff; background: #23232a; }}
  .compare-wrap {{
    position: relative; overflow: hidden; border-radius: 10px; border: 1px solid var(--border);
    background: #060608; user-select: none;
  }}
  .compare-wrap img {{ width: 100%; display: block; }}
  .compare-top {{
    position: absolute; inset: 0; overflow: hidden; width: 50%; border-right: 2px solid #fff;
  }}
  .compare-top img {{ width: 100%; height: 100%; object-fit: cover; max-width: none; }}
  .compare-slider {{
    width: 100%; margin-top: 8px; accent-color: #ffffff; cursor: ew-resize;
  }}
  table {{ width: 100%; border-collapse: collapse; font-size: 13px; margin-top: 10px; }}
  th, td {{ text-align: left; padding: 8px 10px; border-bottom: 1px solid var(--border); font-variant-numeric: tabular-nums; }}
  th {{ color: var(--muted); font-weight: 500; font-size: 11px; text-transform: uppercase; letter-spacing: 0.05em; }}
  tr:hover td {{ background: rgba(255,255,255,0.02); }}
  .tag {{
    display: inline-block; padding: 2px 7px; border-radius: 999px; font-size: 11px;
    border: 1px solid var(--border-hi); color: var(--text); font-family: var(--mono);
  }}
  .tag.ok {{ border-color: rgba(166,227,182,0.4); color: var(--ok); }}
  .tag.warn {{ border-color: rgba(230,201,130,0.4); color: var(--warn); }}
  .tag.bad {{ border-color: rgba(227,142,150,0.4); color: var(--bad); }}
  .links {{ display: flex; gap: 10px; flex-wrap: wrap; margin-top: 10px; }}
  .links a {{
    color: var(--muted); text-decoration: none; font-size: 12px; font-family: var(--mono);
    border: 1px solid var(--border); padding: 4px 8px; border-radius: 6px;
  }}
  .links a:hover {{ color: #fff; border-color: #fff; }}
  .notes {{ margin: 10px 0 0; padding-left: 18px; color: var(--muted); font-size: 13px; }}
  .notes li {{ margin-bottom: 5px; }}
  .sheet-img {{ width: 100%; border-radius: 10px; border: 1px solid var(--border); cursor: zoom-in; background: #060608; }}
  .grid-2 {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(420px, 1fr)); gap: 16px; }}
  .lightbox {{
    position: fixed; inset: 0; z-index: 100; background: rgba(0,0,0,0.94);
    display: none; align-items: center; justify-content: center; flex-direction: column; padding: 24px;
  }}
  .lightbox.open {{ display: flex; }}
  .lightbox img {{ max-width: 96vw; max-height: 86vh; border: 1px solid var(--border-hi); border-radius: 8px; }}
  .lightbox .lb-bar {{ margin-top: 12px; display: flex; gap: 16px; align-items: center; color: var(--muted); font-size: 13px; }}
  .lightbox a {{ color: #fff; }}
  .mono {{ font-family: var(--mono); }}
</style>
</head>
<body>
<header>
  <div class="brand">
    <div class="brand-mark">B</div>
    <h1>Bleshy <span>Milestone I.5 Validation & Inspection Gallery</span></h1>
  </div>
  <nav id="main-nav">
    <button class="active" data-tab="assets">10 Stress-Test Assets</button>
    <button data-tab="materials">41-Material Lab</button>
    <button data-tab="references">Reference Comparisons</button>
    <button data-tab="polygons">Polygon Efficiency</button>
    <button data-tab="benchmarks">Release Benchmarks</button>
    <button data-tab="usability">Agent Usability</button>
  </nav>
</header>

<main>
  <section id="tab-assets" class="section active">
    <h2>Artistic Quality Stress-Test Assets (01–10)</h2>
    <p class="lead">Every asset was built and rendered natively by Bleshy (pure Rust + WGSL). Use the comparison slider to inspect topology, surface normals, and depth directly over the 1080p hero render, or click any image to zoom full resolution.</p>
    <div id="asset-kpis" class="kpi-grid"></div>
    <div id="asset-picker" class="asset-picker"></div>
    <div id="asset-detail"></div>
  </section>

  <section id="tab-materials" class="section">
    <h2>41-Material Shading Laboratory</h2>
    <p class="lead">41 distinct materials across Metals, Organic, Fabrics, Architectural, and Synthetic categories rendered under identical neutral calibration lighting on Spheres, Curved Cloth/Saddle surfaces, and Flat Tiles, plus dramatic lighting and shader calibration tests.</p>
    <div id="materials-content"></div>
  </section>

  <section id="tab-references" class="section">
    <h2>Reference-Driven Iterative Comparisons (5 Assets × 3 Refinement Cycles)</h2>
    <p class="lead">Camera-aligned 8-panel comparisons: (1) Reference, (2) Initial Draft, (3) Improved Final, (4) Silhouette Overlay, (5) Difference Heatmap, (6) Wireframe, (7) World Normals, (8) Material ID. Includes deliberate over-correction rollback verification via checkpoints.</p>
    <div id="references-content"></div>
  </section>

  <section id="tab-polygons" class="section">
    <h2>Polygon Efficiency, QEM Decimation & High-to-Low Normal Baking</h2>
    <p class="lead">Multi-LOD silhouette/SSIM comparison (1k–50k tris), 38k high-poly vs 2k low-poly + 1024px baked normal equivalence test, and explicit QEM edge-case diagnostics.</p>
    <div id="polygons-content"></div>
  </section>

  <section id="tab-benchmarks" class="section">
    <h2>Release-Build Performance & Scalability Benchmarks</h2>
    <p class="lead">Measured on actual host hardware with warm-up + repeated iterations, split CPU prepare / GPU wait / readback / PNG encode timings, instancing comparisons, texture scaling, incremental editing, and 60-cycle sustained execution.</p>
    <div id="benchmarks-content"></div>
  </section>

  <section id="tab-usability" class="section">
    <h2>AI Agent Usability & Command Token Efficiency</h2>
    <p class="lead">Deterministic JSON command comparisons across Config A (low-level primitives), Config B (skills + modifiers/presets), and Config C (compact semantic instancing) across 3 complexity tiers.</p>
    <div id="usability-content"></div>
  </section>
</main>

<div id="lightbox" class="lightbox" onclick="if(event.target===this) closeLb()">
  <img id="lb-img" src="" alt="">
  <div class="lb-bar">
    <span id="lb-cap"></span>
    <a id="lb-link" href="#" target="_blank">Open full resolution ↗</a>
    <button class="view-tab" onclick="closeLb()">Close (Esc)</button>
  </div>
</div>

<script>
const DATA = {payload_str};

const fmtNum = n => (n === null || n === undefined) ? '—' : Number(n).toLocaleString();
const fmtMs = n => (n === null || n === undefined) ? '—' : Number(n).toFixed(2) + ' ms';
const fmtMB = b => (b === null || b === undefined) ? '—' : (Number(b) / (1024*1024)).toFixed(2) + ' MiB';

function openLb(src, cap) {{
  document.getElementById('lb-img').src = src;
  document.getElementById('lb-cap').textContent = cap || src;
  document.getElementById('lb-link').href = src;
  document.getElementById('lightbox').classList.add('open');
}}
function closeLb() {{ document.getElementById('lightbox').classList.remove('open'); }}
document.addEventListener('keydown', e => {{ if (e.key === 'Escape') closeLb(); }});

document.querySelectorAll('#main-nav button').forEach(btn => {{
  btn.addEventListener('click', () => {{
    document.querySelectorAll('#main-nav button').forEach(b => b.classList.remove('active'));
    document.querySelectorAll('main .section').forEach(s => s.classList.remove('active'));
    btn.classList.add('active');
    document.getElementById('tab-' + btn.dataset.tab).classList.add('active');
  }});
}});

// --- 1. ASSETS ---
let selectedAssetIdx = 0;
function renderAssets() {{
  const assets = (DATA.assets && DATA.assets.assets) || [];
  if (!assets.length) {{
    document.getElementById('asset-detail').innerHTML = '<div class="card">No asset data found yet. Run <code>bleshy validate-suite assets</code>.</div>';
    return;
  }}
  const totalUnique = assets.reduce((a, x) => a + (x.validation?.unique_triangles || 0), 0);
  const totalInst = assets.reduce((a, x) => a + (x.validation?.effective_instanced_triangles || 0), 0);
  const avgHeroMs = assets.reduce((a, x) => a + (x.performance?.hero_1080p_render?.render_duration_ms || 0), 0) / assets.length;
  const totalNonManifold = assets.reduce((a, x) => a + (x.validation?.non_manifold_edges || 0), 0);

  document.getElementById('asset-kpis').innerHTML = `
    <div class="kpi"><div class="k">Generated Stress Assets</div><div class="v">${{assets.length}} / 10</div><div class="s">All native .bscene.json + .glb exported</div></div>
    <div class="kpi"><div class="k">Total Unique / Instanced Tris</div><div class="v">${{fmtNum(totalUnique)}}</div><div class="s">${{fmtNum(totalInst)}} rendered via GPU instancing</div></div>
    <div class="kpi"><div class="k">Mean 1080p High Render</div><div class="v">${{fmtMs(avgHeroMs)}}</div><div class="s">End-to-end GPU + readback</div></div>
    <div class="kpi"><div class="k">Non-Manifold Edges</div><div class="v">${{fmtNum(totalNonManifold)}}</div><div class="s">Across all 10 multi-part scenes</div></div>
  `;

  const picker = document.getElementById('asset-picker');
  picker.innerHTML = assets.map((a, i) => `<button class="asset-pill ${{i===selectedAssetIdx?'active':''}}" onclick="selectAsset(${{i}})">${{a.id.slice(0,2)}} · ${{a.title}}</button>`).join('');
  showAsset(selectedAssetIdx);
}}

function selectAsset(idx) {{
  selectedAssetIdx = idx;
  renderAssets();
}}

function showAsset(idx) {{
  const assets = (DATA.assets && DATA.assets.assets) || [];
  const a = assets[idx];
  if (!a) return;
  const base = `../assets/${{a.id}}`;
  const views = [
    ['hero.png', 'Hero (1080p)'],
    ['closeup.png', 'Close-up'],
    ['turnaround_contact_sheet.png', 'Turnaround Sheet'],
    ['front.png', 'Front'],
    ['side.png', 'Side'],
    ['rear.png', 'Rear'],
    ['three_quarter.png', '3/4 View'],
    ['wireframe.png', 'Wireframe'],
    ['normals.png', 'World Normals'],
    ['depth.png', 'Depth Pass'],
    ...(a.secondary_views || []).map(f => [f, f.replace('.png','').replace(/_/g,' ')])
  ];
  const v = a.validation || {{}};
  const p = a.performance || {{}};
  const hr = p.hero_1080p_render || {{}};
  const inBudget = v.unique_triangles >= a.target_tri_min && v.unique_triangles <= a.target_tri_max;

  document.getElementById('asset-detail').innerHTML = `
    <div class="card">
      <div style="display:flex;justify-content:space-between;align-items:baseline;flex-wrap:wrap;gap:12px;">
        <div>
          <h3 style="margin:0;font-size:18px;">${{a.title}} <span class="mono" style="color:var(--muted);font-size:13px;">(${{a.id}})</span></h3>
        </div>
        <div>
          <span class="tag ${{inBudget?'ok':'warn'}}">Unique: ${{fmtNum(v.unique_triangles)}} tris (Target: ${{fmtNum(a.target_tri_min)}}–${{fmtNum(a.target_tri_max)}})</span>
          <span class="tag">Instanced: ${{fmtNum(v.effective_instanced_triangles)}} tris</span>
          <span class="tag ${{v.non_manifold_edges===0?'ok':'warn'}}">Non-manifold: ${{fmtNum(v.non_manifold_edges)}}</span>
        </div>
      </div>

      <div class="view-tabs" id="asset-view-tabs">
        ${{views.map((vw, i) => `<button class="view-tab ${{i===0?'active':''}}" onclick="switchAssetView('${{base}}/${{vw[0]}}','${{vw[1]}}',this)">${{vw[1]}}</button>`).join('')}}
      </div>

      <div class="viewer-grid">
        <div>
          <div class="stage-box">
            <img id="active-asset-img" src="${{base}}/hero.png" alt="${{a.title}}" onclick="openLb(this.src, '${{a.title}}')">
          </div>
          <div style="margin-top:16px;">
            <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:8px;">
              <strong style="font-size:13px;">Interactive Overlay Slider (Hero vs Diagnostic Pass)</strong>
              <div>
                <button class="view-tab active" onclick="setCompareOverlay('${{base}}/wireframe.png',this)">Wireframe</button>
                <button class="view-tab" onclick="setCompareOverlay('${{base}}/normals.png',this)">Normals</button>
                <button class="view-tab" onclick="setCompareOverlay('${{base}}/depth.png',this)">Depth</button>
              </div>
            </div>
            <div class="compare-wrap">
              <img src="${{base}}/hero.png" alt="Hero base">
              <div class="compare-top" id="cmp-top"><img id="cmp-overlay-img" src="${{base}}/wireframe.png" alt="Overlay"></div>
            </div>
            <input type="range" min="0" max="100" value="50" class="compare-slider" oninput="document.getElementById('cmp-top').style.width=this.value+'%'">
          </div>
        </div>

        <div>
          <h4 style="margin:0 0 8px;">Geometry Validation & Memory</h4>
          <table>
            <tr><td>Objects / Instances</td><td class="mono">${{fmtNum(v.object_count)}} / ${{fmtNum(v.total_instances)}}</td></tr>
            <tr><td>Unique Vertices / Tris</td><td class="mono">${{fmtNum(v.unique_vertices)}} / ${{fmtNum(v.unique_triangles)}}</td></tr>
            <tr><td>Effective Instanced Tris</td><td class="mono">${{fmtNum(v.effective_instanced_triangles)}}</td></tr>
            <tr><td>Geometry RAM / Texture RAM</td><td class="mono">${{fmtMB(v.geometry_memory_bytes)}} / ${{fmtMB(v.texture_memory_bytes)}}</td></tr>
            <tr><td>Degenerate Tris / Boundary Edges</td><td class="mono">${{fmtNum(v.degenerate_triangles)}} / ${{fmtNum(v.boundary_edges)}}</td></tr>
            <tr><td>Materials / Textures</td><td class="mono">${{fmtNum(v.material_count)}} / ${{fmtNum(v.texture_count)}}</td></tr>
          </table>

          <h4 style="margin:18px 0 8px;">Measured Timings (1920×1080 High)</h4>
          <table>
            <tr><td>Procedural Generation</td><td class="mono">${{fmtMs(p.generation_ms)}}</td></tr>
            <tr><td>Hero Render Total</td><td class="mono">${{fmtMs(hr.render_duration_ms)}}</td></tr>
            <tr><td>CPU Prepare / GPU Wait / Readback</td><td class="mono">${{fmtMs(hr.cpu_prepare_ms)}} / ${{fmtMs(hr.gpu_wait_ms)}} / ${{fmtMs(hr.readback_copy_ms)}}</td></tr>
            <tr><td>PNG Encode / Draw Calls</td><td class="mono">${{fmtMs(hr.png_encode_ms)}} / ${{fmtNum(hr.draw_calls)}}</td></tr>
            <tr><td>GLB Export Size / Native Size</td><td class="mono">${{fmtMB(p.glb_bytes)}} / ${{fmtMB(p.native_scene_bytes)}}</td></tr>
          </table>

          <h4 style="margin:18px 0 6px;">Generation Pipeline</h4>
          <ul class="notes">${{(a.generation_commands||[]).map(c => `<li class="mono" style="font-size:12px;">${{c}}</li>`).join('')}}</ul>

          <h4 style="margin:16px 0 6px;">Known Limitations & Workarounds</h4>
          <ul class="notes">${{(a.workarounds_and_notes||[]).map(n => `<li>${{n}}</li>`).join('')}}</ul>

          <div class="links">
            <a href="${{base}}/hero.png" target="_blank">hero.png ↗</a>
            <a href="${{base}}/closeup.png" target="_blank">closeup.png ↗</a>
            <a href="${{base}}/asset.glb" download>asset.glb ↓</a>
            <a href="${{base}}/asset.bscene.json" target="_blank">asset.bscene.json ↗</a>
            <a href="${{base}}/validation_report.json" target="_blank">validation_report.json ↗</a>
            <a href="${{base}}/performance.json" target="_blank">performance.json ↗</a>
          </div>
        </div>
      </div>
    </div>
  `;
}}

function switchAssetView(src, label, btn) {{
  document.getElementById('active-asset-img').src = src;
  document.querySelectorAll('#asset-view-tabs .view-tab').forEach(b => b.classList.remove('active'));
  btn.classList.add('active');
}}
function setCompareOverlay(src, btn) {{
  document.getElementById('cmp-overlay-img').src = src;
  btn.parentElement.querySelectorAll('.view-tab').forEach(b => b.classList.remove('active'));
  btn.classList.add('active');
}}

// --- 2. MATERIALS ---
function renderMaterials() {{
  const m = DATA.materials;
  if (!m) {{ document.getElementById('materials-content').innerHTML = '<div class="card">Run <code>bleshy validate-suite materials</code>.</div>'; return; }}
  const mats = m.materials || [];
  const pbrCount = mats.filter(x => x.physically_based).length;
  document.getElementById('materials-content').innerHTML = `
    <div class="kpi-grid">
      <div class="kpi"><div class="k">Total Lab Materials</div><div class="v">${{m.total_materials}}</div><div class="s">5 categories: Metals, Organic, Fabrics, Arch, Synthetic</div></div>
      <div class="kpi"><div class="k">Physically Based vs Approx</div><div class="v">${{pbrCount}} / ${{mats.length - pbrCount}}</div><div class="s">Honest classification of shader approximations</div></div>
      <div class="kpi"><div class="k">Flat Tile Swatches</div><div class="v">${{(m.flat_slugs||[]).length}}</div><div class="s">Architectural, fabric & brushed surface validation</div></div>
    </div>
    <div class="grid-2">
      <div class="card"><h3>41 Materials — Standard Spheres (Neutral Calibration)</h3><img class="sheet-img" src="../materials/material_lab_spheres_neutral.png" onclick="openLb(this.src,'41 Materials — Neutral Spheres')"></div>
      <div class="card"><h3>41 Materials — Curved Cloth / Saddle Surface (Fresnel & Grazing)</h3><img class="sheet-img" src="../materials/material_lab_curved_neutral.png" onclick="openLb(this.src,'41 Materials — Curved Drape')"></div>
      <div class="card"><h3>Flat Architectural & Fabric Tiles</h3><img class="sheet-img" src="../materials/material_lab_flat_tiles.png" onclick="openLb(this.src,'Flat Architectural & Fabric Tiles')"></div>
      <div class="card"><h3>Dramatic Lighting Comparison (12 Showcase Materials)</h3><img class="sheet-img" src="../materials/material_lab_dramatic.png" onclick="openLb(this.src,'Dramatic Lighting Comparison')"></div>
    </div>
    <div class="card">
      <h3>Shader Calibration & Feature Verification</h3>
      <div class="grid-2" style="margin-top:12px;">
        <div><p class="lead" style="margin-bottom:8px;">5×5 Roughness × Metallic Calibration Grid</p><img class="sheet-img" src="../materials/roughness_metallic_5x5.png" onclick="openLb(this.src,'Roughness x Metallic 5x5')"></div>
        <div><p class="lead" style="margin-bottom:8px;">Extensions Strip (Normal, Clearcoat, Anisotropy, Sheen, SSS, Glass, Emissive)</p><img class="sheet-img" src="../materials/shader_extensions_strip.png" onclick="openLb(this.src,'Shader Extensions Strip')"></div>
        <div><p class="lead" style="margin-bottom:8px;">Mipmap Filtering & Texture Seam Horizon Test</p><img class="sheet-img" src="../materials/mipmap_filtering_horizon.png" onclick="openLb(this.src,'Mipmap Horizon Test')"></div>
      </div>
    </div>
    <div class="card">
      <h3>Complete 41-Material Specification & Honesty Matrix</h3>
      <table>
        <thead><tr><th>#</th><th>Material</th><th>Category</th><th>Model</th><th>Tex RAM</th><th>Render</th><th>Implementation & Fidelity Notes</th></tr></thead>
        <tbody>
          ${{mats.map((x, i) => `<tr>
            <td class="mono">${{i+1}}</td>
            <td><strong>${{x.label}}</strong></td>
            <td>${{x.category}}</td>
            <td><span class="tag ${{x.physically_based?'ok':'warn'}}">${{x.physically_based?'PBR':'Approx/Stylised'}}</span></td>
            <td class="mono">${{fmtMB(x.texture_bytes)}}</td>
            <td class="mono">${{fmtMs(x.render_ms)}}</td>
            <td style="color:var(--muted)">${{x.fidelity_note}}</td>
          </tr>`).join('')}}
        </tbody>
      </table>
    </div>
  `;
}}

// --- 3. REFERENCES ---
function renderReferences() {{
  const r = DATA.references;
  if (!r || !r.cases) {{ document.getElementById('references-content').innerHTML = '<div class="card">Run <code>bleshy validate-suite references</code>.</div>'; return; }}
  document.getElementById('references-content').innerHTML = `
    <div class="card">
      <h3>Metric Limitations (Documented Explicitly)</h3>
      <ul class="notes">${{(r.metric_limitations||[]).map(l => `<li>${{l}}</li>`).join('')}}</ul>
    </div>
    ${{r.cases.map(c => `
      <div class="card">
        <div style="display:flex;justify-content:space-between;flex-wrap:wrap;gap:8px;align-items:baseline;">
          <h3 style="margin:0;">${{c.asset_id}}</h3>
          <span class="tag ${{c.rollback_tested_and_verified?'ok':'bad'}}">Checkpoint Rollback: ${{c.rollback_tested_and_verified?'VERIFIED':'FAILED'}}</span>
        </div>
        <p style="color:var(--muted);font-size:12px;margin:6px 0 12px;"><strong>Provenance:</strong> ${{c.reference_provenance}}<br><strong>Caveat:</strong> ${{c.single_view_caveat}}</p>
        <img class="sheet-img" src="../reference_comparisons/${{c.asset_id}}/comparison_8panel.png" onclick="openLb(this.src,'${{c.asset_id}} — 8-Panel Comparison')">
        <table>
          <thead><tr><th>Iteration</th><th>Action</th><th>Mask IoU</th><th>Windowed SSIM</th><th>RMSE</th><th>CIEDE2000 ΔE</th><th>BBox IoU</th></tr></thead>
          <tbody>
            ${{(c.iterations||[]).map(it => `<tr>
              <td class="mono">${{it.stage}}</td>
              <td>${{it.action}}</td>
              <td class="mono">${{it.mask_iou}}</td>
              <td class="mono">${{it.ssim}}</td>
              <td class="mono">${{it.rmse}}</td>
              <td class="mono">${{it.ciede2000}}</td>
              <td class="mono">${{it.bbox_iou}}</td>
            </tr>`).join('')}}
          </tbody>
        </table>
      </div>
    `).join('')}}
  `;
}}

// --- 4. POLYGONS ---
function renderPolygons() {{
  const p = DATA.polygons;
  if (!p) {{ document.getElementById('polygons-content').innerHTML = '<div class="card">Run <code>bleshy validate-suite polygons</code>.</div>'; return; }}
  const bk = p.baked_normal_vs_highpoly || {{}};
  document.getElementById('polygons-content').innerHTML = `
    <div class="card">
      <h3>High-Poly (${{fmtNum(bk.highpoly_triangles)}} tris) vs Low-Poly (${{fmtNum(bk.lowpoly_triangles)}} tris) + 1024px Baked Normal Map</h3>
      <p class="lead" style="margin-bottom:12px;">Left: High-poly sculpted mesh · Center: Unbaked 2k low-poly · Right: 2k low-poly + baked normal map (${{bk.triangle_reduction_factor}}× polygon reduction, baked in ${{fmtMs(bk.bake_1024_ms)}}, SSIM improved from <strong>${{bk.ssim_unbaked_vs_high}}</strong> → <strong>${{bk.ssim_baked_vs_high}}</strong>).</p>
      <img class="sheet-img" src="../polygon_comparisons/${{bk.strip_image}}" onclick="openLb(this.src,'High-Poly vs Low-Poly + Baked Normal')">
    </div>
    <div class="card">
      <h3>QEM Decimation Hard Edge-Case Diagnostics</h3>
      <table>
        <thead><tr><th>Torture Case</th><th>Before Tris</th><th>After Tris</th><th>Finding</th></tr></thead>
        <tbody>
          ${{(p.qem_failure_diagnostics||[]).map(q => `<tr><td class="mono">${{q.case}}</td><td class="mono">${{fmtNum(q.before_tris)}}</td><td class="mono">${{fmtNum(q.after_tris)}}</td><td style="color:var(--muted)">${{q.finding}}</td></tr>`).join('')}}
        </tbody>
      </table>
    </div>
    ${{(p.assets||[]).map(a => `
      <div class="card">
        <h3>${{a.asset_id}} — Multi-LOD Color & Wireframe Comparison (Baseline: ${{fmtNum(a.baseline_unique_triangles)}} tris)</h3>
        <img class="sheet-img" src="../polygon_comparisons/${{a.grid_image}}" onclick="openLb(this.src,'${{a.asset_id}} LOD Grid')">
        <table>
          <thead><tr><th>Target</th><th>Actual Tris</th><th>Process</th><th>Geom RAM</th><th>Render</th><th>Mask IoU</th><th>SSIM</th><th>Non-Manifold</th></tr></thead>
          <tbody>
            ${{(a.levels||[]).map(l => `<tr>
              <td class="mono">${{fmtNum(l.target_triangles)}}</td>
              <td class="mono">${{fmtNum(l.actual_triangles)}}</td>
              <td class="mono">${{fmtMs(l.process_ms)}}</td>
              <td class="mono">${{fmtMB(l.geometry_memory_bytes)}}</td>
              <td class="mono">${{fmtMs(l.render_ms)}}</td>
              <td class="mono">${{l.silhouette_iou_vs_full}}</td>
              <td class="mono">${{l.ssim_vs_full}}</td>
              <td class="mono">${{l.non_manifold_edges}}</td>
            </tr>`).join('')}}
          </tbody>
        </table>
      </div>
    `).join('')}}
  `;
}}

// --- 5. BENCHMARKS ---
function renderBenchmarks() {{
  const b = DATA.benchmarks;
  if (!b) {{ document.getElementById('benchmarks-content').innerHTML = '<div class="card">Run <code>bleshy validate-suite benchmarks</code>.</div>'; return; }}
  const sys = b.system || {{}};
  document.getElementById('benchmarks-content').innerHTML = `
    <div class="kpi-grid">
      <div class="kpi"><div class="k">CPU</div><div class="v" style="font-size:16px;">${{sys.cpu||'—'}}</div><div class="s">${{sys.os||''}} · ${{sys.system_ram_gb||'?'}} GB RAM</div></div>
      <div class="kpi"><div class="k">GPU Adapter</div><div class="v" style="font-size:16px;">${{sys.gpu_adapter||'—'}}</div><div class="s">Backend: ${{sys.gpu_backend||'—'}} · VRAM Total: ${{sys.gpu_vram_total_mib||'?'}} MiB</div></div>
      <div class="kpi"><div class="k">Build Profile</div><div class="v" style="font-size:16px;">${{(sys.build_profile||'release').toUpperCase()}}</div><div class="s">Driver: ${{sys.gpu_driver_info||'—'}}</div></div>
    </div>

    <div class="card">
      <h3>8.1 Geometry Scalability (Median Warm Timings, 1k → 5M Triangles)</h3>
      <table>
        <thead><tr><th>Target</th><th>Actual Tris</th><th>Geom RAM</th><th>Generate</th><th>Validate</th><th>BVH Build</th><th>10k Rays</th><th>QEM 50%</th><th>GLB Export</th></tr></thead>
        <tbody>
          ${{(b.geometry_scalability||[]).map(g => `<tr>
            <td class="mono">${{fmtNum(g.target_tris)}}</td>
            <td class="mono">${{fmtNum(g.actual_tris)}}</td>
            <td class="mono">${{fmtMB(g.render_mesh_memory_bytes)}}</td>
            <td class="mono">${{fmtMs(g.primitive_generate?.median_ms)}}</td>
            <td class="mono">${{fmtMs(g.validate_mesh?.median_ms)}}</td>
            <td class="mono">${{fmtMs(g.bvh_build?.median_ms)}}</td>
            <td class="mono">${{fmtMs(g.ray_10k_queries?.median_ms)}}</td>
            <td class="mono">${{fmtMs(g.qem_decimate_50pct?.median_ms)}}</td>
            <td class="mono">${{fmtMs(g.io?.glb_export?.median_ms)}}</td>
          </tr>`).join('')}}
        </tbody>
      </table>
    </div>

    <div class="card">
      <h3>8.2 Rendering Scalability (1920×1080 Standard — Split CPU / GPU / Readback / PNG)</h3>
      <table>
        <thead><tr><th>Workload</th><th>Rendered Tris</th><th>Draws</th><th>Cold Total</th><th>Warm Median</th><th>CPU Prep</th><th>GPU Wait</th><th>Readback</th><th>PNG Encode</th></tr></thead>
        <tbody>
          ${{(b.rendering_triangle_scalability||[]).map(r => `<tr>
            <td class="mono">${{r.workload}}</td>
            <td class="mono">${{fmtNum(r.rendered_triangles)}}</td>
            <td class="mono">${{r.draw_calls}}</td>
            <td class="mono">${{fmtMs(r.total_ms?.cold_ms)}}</td>
            <td class="mono"><strong>${{fmtMs(r.total_ms?.median_ms)}}</strong></td>
            <td class="mono">${{fmtMs(r.cpu_prepare_ms?.median_ms)}}</td>
            <td class="mono">${{fmtMs(r.gpu_wait_ms?.median_ms)}}</td>
            <td class="mono">${{fmtMs(r.readback_copy_ms?.median_ms)}}</td>
            <td class="mono">${{fmtMs(r.png_encode_ms)}}</td>
          </tr>`).join('')}}
        </tbody>
      </table>
    </div>

    <div class="card">
      <h3>8.3 Instancing Scalability (Instanced vs Non-Instanced, 1280×720)</h3>
      <table>
        <thead><tr><th>Instances</th><th>Instanced Draws</th><th>Instanced Median</th><th>Non-Instanced Draws</th><th>Non-Instanced Median</th></tr></thead>
        <tbody>
          ${{(b.instancing_scalability||[]).map(x => `<tr>
            <td class="mono">${{fmtNum(x.instance_count)}}</td>
            <td class="mono">${{x.instanced?.draw_calls}}</td>
            <td class="mono"><strong>${{fmtMs(x.instanced?.frame_ms?.median_ms)}}</strong></td>
            <td class="mono">${{x.non_instanced?.draw_calls ?? 'Skipped'}}</td>
            <td class="mono">${{x.non_instanced?.frame_ms ? fmtMs(x.non_instanced.frame_ms.median_ms) : (x.non_instanced?.skipped || '—')}}</td>
          </tr>`).join('')}}
        </tbody>
      </table>
    </div>

    <div class="card">
      <h3>8.4 Texture Scalability (512² → 8192²)</h3>
      <table>
        <thead><tr><th>Resolution</th><th>CPU RGBA</th><th>GPU Mipmapped</th><th>Proc Gen</th><th>Material Bake</th><th>Cold Upload+Render</th><th>Warm Cached Render</th></tr></thead>
        <tbody>
          ${{(b.texture_scalability||[]).map(t => `<tr>
            <td class="mono">${{t.resolution}}</td>
            <td class="mono">${{fmtMB(t.cpu_rgba_bytes)}}</td>
            <td class="mono">${{fmtMB(t.gpu_mipmapped_bytes)}}</td>
            <td class="mono">${{fmtMs(t.procedural_gen_ms?.median_ms)}}</td>
            <td class="mono">${{fmtMs(t.material_bake_ms?.median_ms)}}</td>
            <td class="mono">${{fmtMs(t.cold_upload_and_render_ms)}}</td>
            <td class="mono"><strong>${{fmtMs(t.warm_cached_render_ms?.median_ms)}}</strong></td>
          </tr>`).join('')}}
        </tbody>
      </table>
    </div>

    <div class="card">
      <h3>8.5 Incremental Editing & 8.6 Sustained 60-Cycle Execution</h3>
      <div class="grid-2">
        <div>
          <table>
            <thead><tr><th>Isolated Edit Operation</th><th>CPU Edit</th><th>Re-render</th></tr></thead>
            <tbody>
              ${{(b.incremental_editing?.operations||[]).map(o => `<tr><td class="mono">${{o.op}}</td><td class="mono">${{fmtMs(o.cpu_edit_ms)}}</td><td class="mono">${{fmtMs(o.rerender_ms)}}</td></tr>`).join('')}}
            </tbody>
          </table>
        </div>
        <div>
          <p style="color:var(--muted);font-size:13px;">Start RAM: <strong class="mono">${{b.sustained_execution_60_cycles?.ram_start_mib ?? '—'}} MiB</strong> · End RAM: <strong class="mono">${{b.sustained_execution_60_cycles?.ram_end_mib ?? '—'}} MiB</strong> · After Cache Clear: <strong class="mono">${{b.sustained_execution_60_cycles?.ram_after_cache_clear_mib ?? '—'}} MiB</strong></p>
          <table>
            <thead><tr><th>Cycle</th><th>Cycle Time</th><th>Process RAM</th><th>GPU Mesh Cache</th><th>GPU Tex Cache</th></tr></thead>
            <tbody>
              ${{(b.sustained_execution_60_cycles?.samples||[]).map(s => `<tr><td class="mono">${{s.cycle}}</td><td class="mono">${{fmtMs(s.cycle_ms)}}</td><td class="mono">${{s.process_ram_mib ?? '—'}} MiB</td><td class="mono">${{fmtMB(s.gpu_cached_mesh_bytes)}}</td><td class="mono">${{fmtMB(s.gpu_cached_texture_bytes)}}</td></tr>`).join('')}}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  `;
}}

// --- 6. USABILITY ---
function renderUsability() {{
  const u = DATA.usability;
  if (!u) {{ document.getElementById('usability-content').innerHTML = '<div class="card">Run <code>bleshy validate-suite usability</code>.</div>'; return; }}
  document.getElementById('usability-content').innerHTML = `
    <div class="card">
      <h3>Command Efficiency Comparison (Config A vs B vs C)</h3>
      <p style="color:var(--muted);font-size:13px;">${{u.methodology}}</p>
      <table>
        <thead><tr><th>Asset Tier</th><th>Configuration</th><th>Commands</th><th>Req Bytes</th><th>Resp Bytes</th><th>Est. Tokens</th><th>Failed</th><th>Exec Time</th></tr></thead>
        <tbody>
          ${{(u.runs||[]).map(r => `<tr>
            <td class="mono">${{r.tier}}</td>
            <td><strong>${{r.config}}</strong></td>
            <td class="mono">${{r.commands}}</td>
            <td class="mono">${{fmtNum(r.request_bytes)}}</td>
            <td class="mono">${{fmtNum(r.response_bytes)}}</td>
            <td class="mono"><strong>${{fmtNum(r.estimated_tokens_total)}}</strong></td>
            <td class="mono">${{r.failed_ops}}</td>
            <td class="mono">${{fmtMs(r.execution_ms)}}</td>
          </tr>`).join('')}}
        </tbody>
      </table>
    </div>
    <div class="grid-2">
      <div class="card"><h3>Current Verbosity Pain Points</h3><ul class="notes">${{(u.verbosity_pain_points||[]).map(x => `<li>${{x}}</li>`).join('')}}</ul></div>
      <div class="card"><h3>Recommended Milestone II Abstractions</h3><ul class="notes">${{(u.recommended_milestone_ii_abstractions||[]).map(x => `<li class="mono" style="font-size:12px;">${{x}}</li>`).join('')}}</ul></div>
    </div>
  `;
}}

renderAssets();
renderMaterials();
renderReferences();
renderPolygons();
renderBenchmarks();
renderUsability();
</script>
</body>
</html>
"##
    );

    if let Some(p) = out_html.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::write(out_html, html)?;
    Ok(())
}
