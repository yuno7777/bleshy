"""Cross-check trial records against independently decoded exports and saved scenes."""
from pathlib import Path
import json,statistics,sys
from PIL import Image,ImageDraw
here=Path(__file__).parent
sys.path.insert(0,str(here.parent/'milestone5'))
from check_glb import check

root=Path('out/m6')
a,b=[json.loads((here/(label+'.json')).read_text()) for label in ('baseline','candidate')]
assert a['driver']==b['driver'] and a['briefs']==b['briefs']
assert len(a['rows'])==len(b['rows'])==16
ids={r['id'] for r in a['rows'] if r['status']=='ok'}
for report in (a,b):
    for r in report['rows']:
        if r['status']=='no_direct_recipe' and report is a: continue
        assert r['status']=='ok'
        directory=root/report['run']/f"{r['id']:02}"
        assert check(directory/'scene.glb')==r['triangles']
        objects=json.loads((directory/'scene.bscene.json').read_text())
        if report is b:
            parts=[o for o in objects['objects'].values() if o.get('mesh')]
            assert len(parts)>1 and len({o['name'] for o in parts})==len(parts)
            assert all(objects['meshes'][o['mesh']]['editable'] for o in parts)
            print(r['id'],len(parts))
    for rows in ([r for r in report['rows'] if r['id'] in ids],report['rows'] if report is b else []):
        if rows:
            print(len(rows),[statistics.median(r[k] for r in rows) for k in ('build_ms','total_ms','peak_mib','triangles')])

im=Image.new('RGB',(1250,287),'#151721')
draw=ImageDraw.Draw(im)
for i,(title,path) in enumerate([('Input','baseline/11/three_quarter'),('Relative depth','depth-11'),('Initial reconstruction','unmasked'),('Masked and reoriented','refined/preview'),('DINO selection + part edit','selected/preview')]):
    im.paste(Image.open(root/(path+'.png')).resize((242,242)),(4+250*i,4))
    draw.text((10+250*i,258),title,fill='white')
im.save(here/'perception.png')
