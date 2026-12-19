"""Frozen stdio pilot. Run from repo root, with an immutable executable copy."""
import hashlib,json,subprocess,sys,time
from pathlib import Path
import psutil
from PIL import Image,ImageDraw
here=Path(__file__).parent
briefs=here/'briefs.json'
run=sys.argv[1]
assert run in ('baseline','candidate')
exe=Path('out/m6')/(run+'.exe')
root=exe.parent/run
root.mkdir(exist_ok=True)
def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()
def fingerprint():
    return dict(binary=digest(exe),briefs=digest(briefs),driver=digest(Path(__file__)),
                sources=hashlib.sha256(''.join(digest(x) for x in sorted(Path('crates').rglob('*.rs'))).encode()).hexdigest())
initial=fingerprint()
assert not exe.stat().st_mode & 0o200
report=dict(**initial,run=run,rows=[])
for i,(category,prompt,recipe) in enumerate(json.loads(briefs.read_text(encoding='utf-8-sig')),1):
    assert digest(exe)==initial['binary']
    folder=root/f'{i:02}'
    folder.mkdir(exist_ok=True)
    r=dict(id=i,prompt=prompt,category=category,request_bytes=0,response_bytes=0)
    report['rows'].append(r)
    if run=='candidate':
        cmd=dict(op='generate_asset',intent=prompt,max_triangles=100000)
    elif recipe=='character':
        cmd=dict(op='create_character',name='Subject',outfit=dict(hood=i==2,cargo=i==2),coat='#397849' if i==1 else '#225487')
    elif recipe:
        cmd=dict(op='create_recipe',prefix='Subject',spec=dict(recipe=recipe))
    else:
        r['status']='no_direct_recipe'
        continue
    r['command']=cmd
    with subprocess.Popen([str(exe),'mcp'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,stderr=subprocess.DEVNULL) as p:
        proc=psutil.Process(p.pid)
        def call(**kw):
            msg=json.dumps(dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(name='bleshy_exec',arguments=dict(command=kw))),separators=(',',':'))
            p.stdin.write(msg+'\n')
            p.stdin.flush()
            raw=p.stdout.readline()
            r['request_bytes']+=len(msg.encode())
            r['response_bytes']+=len(raw.encode())
            result=json.loads(json.loads(raw)['result']['content'][0]['text'])
            if not result.get('ok'):raise ValueError(str(result.get('error'))[:250])
            return result.get('data')
        try:
            call(op='set_lighting_preset',preset='studio_product')
            start=time.perf_counter()
            data=call(**cmd)
            r['build_ms']=round(1000*(time.perf_counter()-start),2)
            r['triangles']=data['total_triangles']
            assert r['triangles']<=100000
            r['route']=data.get('mode','native')
            call(op='frame_camera',view='three_quarter',margin=1.12)
            call(op='save_scene',path=str(folder/'scene.bscene.json'))
            call(op='export_asset',path=str(folder/'scene.glb'))
            for view in ['three_quarter','front','back']:
                call(op='frame_camera',view=view,margin=1.12)
                call(op='render_view',backend='cpu_only',width=384,height=384,output_path=str(folder/(view+'.png')))
            r.update(status='ok',total_ms=round(1000*(time.perf_counter()-start),2))
        except Exception as e:
            r.update(status='error',error=str(e)[:250])
        finally:
            r['peak_mib']=round(proc.memory_info().peak_wset/1048576,2)
            p.stdin.close()
            p.wait(timeout=8)
    print(i,r['status'],r.get('error',''),flush=True)
assert initial==fingerprint()
(here/(run+'.json')).write_text(json.dumps(report,indent=2)+'\n')
if run=='candidate':
    for page in range(2):
        im=Image.new('RGB',(1060,1252),'#151721')
        draw=ImageDraw.Draw(im)
        for k in range(8):
            i=page*8+k+1
            x=k%2*530
            y=k//2*313
            draw.text((x+8,y+4),f"{i:02}   "+report['rows'][i-1]['prompt'],fill='white')
            for j,label in enumerate(('baseline','candidate')):
                src=root.parent/label/f'{i:02}'/'three_quarter.png'
                u=x+8+j*258
                if src.exists():im.paste(Image.open(src).resize((250,250)),(u,y+29))
                else:draw.text((u+12,y+140),'No direct recipe',fill='#bbc0cd')
                draw.text((u,y+284),label.upper(),fill='#becad9')
        im.save(root.parent/f'comparison{page+1}.png')
