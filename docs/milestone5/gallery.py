"""Build an offline comparison from two native validate-suite output directories."""
import base64
import html
import json
import pathlib
import sys

base, current = map(pathlib.Path, sys.argv[1:])
rows = json.loads((current/'reports/assets_summary.json').read_text())['assets']
assert len(rows) == 40
categories = ('portrait character equipment robot vehicle architecture creature electronics '
              'vegetation environment portrait character home electronics architecture '
              'vegetation creature vehicle architecture architecture').split()
categories.extend(task[1] for task in json.loads(pathlib.Path(__file__).with_name('tasks.json').read_text()))
with (current/'index.html').open('w', encoding='utf-8') as out:
    def write(text):
        print(text, file=out)

    write("""<!doctype html><html lang=en><meta charset=utf-8>
<meta name=viewport content="width=device-width,initial-scale=1"><title>Bleshy / Form studies</title>
<link rel="icon" href="data:,"><style>
:root{color-scheme:light dark;font:16px/1.5 system-ui}
body{max-width:1400px;margin:auto;padding:3vw}h1{letter-spacing:-.05em;font-size:clamp(2rem,6vw,4rem);margin:0}
header,div{display:flex;gap:12px;flex-wrap:wrap}select{font:inherit;padding:6px;border-radius:6px}
article{margin:3em 0}figure{margin:0;flex:1 1 360px;min-width:0}
img{width:100%;border-radius:8px}h2{font-size:1.25rem;margin:0}p{margin:.5rem 0 1rem}
a{color:inherit}small{opacity:.8}
.compare{position:relative;display:block;max-width:100%;background:#151925;border-radius:8px}
.compare img{display:block}.compare img+img{position:absolute;inset:0;clip-path:inset(0 0 0 50%)}
input{width:100%;accent-color:#da7145}nav{display:flex;gap:14px;flex-wrap:wrap;margin-top:8px}
header{position:sticky;top:0;z-index:1;background:Canvas;padding:12px 0}
@media(max-width:680px){header{position:static}select{max-width:100%}}
</style><h1>Form studies</h1>
<p>Milestone V &nbsp; / &nbsp; 20 challenge attempts, 5 portraits, 20 original scenes and 20 assembly studies. Geometry checks exclude collisions.</p>
<header><select aria-label="Category"><option value="">All categories</option>""")
    for category in sorted(set(categories+["challenge"])):
        write(f'<option>{category}</option>')
    write("""</select><select aria-label="Generation"><option value="">All generation methods</option>
<option>Base mesh</option><option>Native challenge</option><option>Standalone</option><option>Assembly</option></select>
<select aria-label="Geometry"><option value="">All geometry</option><option>Valid</option><option>Invalid</option></select>
<select aria-label="Quality review"><option value="">All reviews</option><option>Character review</option><option>Unscored</option></select></header>""")
    def links(directory,items):
        write('<nav>')
        for title,file in items:
            asset=directory/file
            if asset.exists():
                write(f'<a href="{asset.relative_to(current).as_posix()}">{title}</a>')
        write('</nav>')

    portrait=current/'realism'
    face=json.loads((portrait/'input.json').read_text())
    write(f'<article data-tags="portrait|Base mesh|Valid|Character review"><h2>Portrait study · straight fringe</h2><p>CC0 MakeHuman head · {face["triangles"]:,} triangles · offline CPU lighting</p><div>')
    for view,label in [('sculpt','Clay without hair'),('studio','Hair and materials')]:
        image=base64.b64encode((portrait/(view+'.png')).read_bytes()).decode()
        write(f'<figure><img alt="{label}" src="data:image/png;base64,{image}"><figcaption>{label}</figcaption></figure>')
    write('</div><p>Studio highlights and fine streak shading are specific to the offline renderer.</p>')
    links(portrait,[('GLB','portrait.glb'),('Scene','portrait.bscene.json'),('Standard render','detail.png'),('Side','profile.png'),('Wire','wire.png'),('Spec','input.json')])
    links(current/'mounted',[('Full character GLB','asset.glb'),('Full scene','asset.bscene.json'),('Full view','hero.png'),('MCP input','input.json')])
    write('</article>')
    for key,title in [('layered','Layered cut'),('stylized','Stylized cut')]:
        folder=current/key
        details=json.loads((folder/'input.json').read_text())
        write(f'<article data-tags="portrait|Base mesh|Valid|Character review"><h2>{title}</h2><p>CC0 MakeHuman head · {details["triangles"]:,} triangles · offline CPU portrait and standard side view</p><div>')
        for view in ('studio','profile'):
            image=base64.b64encode((folder/(view+'.png')).read_bytes()).decode()
            write(f'<figure><img loading="lazy" alt="{title} {view}" src="data:image/png;base64,{image}"><figcaption>{view.title()}</figcaption></figure>')
        write('</div>')
        links(folder,[('GLB','portrait.glb'),('Scene','portrait.bscene.json'),('Front','front.png'),('Rear','rear.png'),('Wire','wire.png'),('Spec','input.json')])
        write('</article>')
    studies=sorted(x for x in (current/'studies').iterdir() if x.is_dir())
    objects=sorted(x for x in (current/'objects').iterdir() if x.is_dir())
    stats={r['study']:r for r in json.loads((current/'studies/stats.json').read_text())}
    notes=['Shared hairstyle, simplified shoes','Hood is a folded volume. Check cuff fit','Eyewear present, facial aging missing','Coat lacks cloth simulation','Static stride, limited sportswear','Belt present, limited equipment','Metal sleeve with rings, no working prosthesis','Shared jacket pattern','Rigid tool sockets','Flat band and simplified dial','Fork and seat need mechanical review','Separate barrel, no removal mechanism','Separate feather volumes','Simplified joints and muzzle','Ellipsoid foliage clusters','Legs are static','Shop interior missing','Furniture and shelving lack joinery','Static seat and armrests','Dial has no printed frequencies']
    for directory in studies[:8]+objects+studies[8:]:
        name=directory.name
        d=json.loads((directory/'input.json').read_text())
        assisted=directory.parent.name=='studies'
        mode='Base mesh' if assisted else 'Native challenge'
        tag='character' if assisted else 'challenge'
        review='Character review' if assisted else 'Unscored'
        valid='Valid' if d['valid'] else 'Invalid'
        title=name.split('-',1)[1].title()
        note=notes[int(name[:2])-1] if directory not in studies[8:] else 'Portrait study · Shared hair silhouette'
        cost=(f"{stats[name]['elapsed_ms']} ms including renders · {stats[name]['sampled_peak_bytes']/1048576:.1f} MiB sampled peak" if assisted else f"{d['build_validate_stdio_ms']:.0f} ms build and validate over MCP")
        write(f'<article data-tags="{tag}|{mode}|{valid}|{review}"><h2>{title}</h2><p>{mode} · {valid} geometry · {d["triangles"]:,} triangles · {cost}</p><div>')
        for view in ['hero','detail' if assisted else 'front','clay']:
            image=base64.b64encode((directory/(view+'.png')).read_bytes()).decode()
            write(f'<figure><img loading="lazy" alt="{title} {view}" src="data:image/png;base64,{image}"><figcaption>{view.title()}</figcaption></figure>')
        write(f'</div><p>{note}</p>')
        stem='portrait' if assisted else 'asset'
        links(directory,[('GLB',stem+'.glb'),('Scene',stem+'.bscene.json'),('Profile','profile.png' if assisted else 'left.png'),('Rear','rear.png' if assisted else 'back.png'),('Wire','wire.png' if assisted else 'wireframe.png'),('Unlit','unlit.png' if assisted else 'unlit_base_color.png'),('Normals','normals.png' if assisted else 'world_normals.png'),('Spec','input.json')])
        if directory in studies[:8]:
            native=current/'native'/name
            info=json.loads((native/'input.json').read_text())
            write(f'<h3>Native procedural version · {info["triangles"]:,} triangles · {info["stdio_ms"]} ms over MCP</h3><div>')
            for view in ('hero','detail','profile'):
                image=base64.b64encode((native/(view+'.png')).read_bytes()).decode()
                write(f'<figure><img loading="lazy" alt="Native {title} {view}" src="data:image/png;base64,{image}"><figcaption>Native {view}</figcaption></figure>')
            write('</div>')
            links(native,[('Native GLB','asset.glb'),('Scene','asset.bscene.json'),('Rear','rear.png'),('Wire','wireframe.png'),('Spec','input.json')])
        write('</article>')

    for i, row in enumerate(rows):
        name = row['id']
        v = row['validation']
        mode = 'Standalone' if i < 20 else 'Assembly'
        valid = 'Valid' if v['all_valid'] else 'Invalid'
        review = 'Character review' if categories[i] in ('portrait','character') else 'Unscored'
        write(f'<article data-tags="{categories[i]}|{mode}|{valid}|{review}"><h2>{i+1:02} &nbsp; {html.escape(row["title"])}</h2>')
        write(f'<p>{valid} geometry · {v["effective_instanced_triangles"]:,} triangles · {mode} · <a href="assets/{name}/">Scene files</a></p><div>')
        views = [(base,'hero','Baseline')] if i < 20 else []
        views += [(current,'hero','Current')]
        if i >= 20:
            views.append((current,'clay','Clay'))
        if review == 'Character review':
            if i < 20:
                views.append((base,'closeup','Baseline detail'))
            views.append((current,'closeup','Current detail'))
        for j,(folder,view,label) in enumerate(views):
            if j==2:
                write('</div><div>')
            image = base64.b64encode((folder/'assets'/name/(view+'.png')).read_bytes()).decode()
            write(f'<figure><img loading="lazy" alt="{label} {name}" src="data:image/png;base64,{image}"><figcaption>{label}</figcaption></figure>')
        write('</div>')
        if i<20:
            write('<details><summary>Compare baseline on the left with current on the right</summary><div class="compare"></div><input aria-label="Reveal baseline" type="range" min="0" max="100" value="50"></details>')
        write(f'<small>Generation {row["performance"]["generation_ms"]:.1f} ms · Working set {row["performance"]["process_ram_mib"]} MiB</small>')
        links(current/'assets'/name,[('GLB','asset.glb'),('Turnaround','turnaround_contact_sheet.png'),('Clay','clay.png'),('Wire','wireframe.png'),('Normals','normals.png'),('Validation','validation_report.json')])
        write('</article>')
    write("""<script>
for(const d of document.querySelectorAll("details")){
 d.ontoggle=()=>{
 const frame=d.querySelector(".compare");
 if(!d.open||frame.children.length)return;
 const imgs=d.parentElement.querySelectorAll("figure img");
 frame.append(imgs[0].cloneNode(),imgs[1].cloneNode());
 const slider=d.querySelector("input");
 slider.oninput=()=>frame.lastChild.style.clipPath="inset(0 0 0 "+slider.value+"%)";
 };
}
const filters=[...document.querySelectorAll('select')];
for(const f of filters)f.onchange=()=>{
for(const row of document.querySelectorAll('article')){
const tags=row.dataset.tags.split('|');
row.hidden=filters.some((s,i)=>s.value && s.value!==tags[i]);
}};
</script></html>""")
