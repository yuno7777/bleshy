"""Exercise the native MCP character path alongside the hm08 versions."""
from pathlib import Path
import json
import math
import subprocess
import sys
import time

root=Path("out/milestone5/artistic_quality")
portrait="--portrait" in sys.argv[2:]
for source in sorted((root/"studies").glob("0[1-8]-*/input.json")):
    opts=json.loads(source.read_text())
    name=source.parent.name
    if portrait and not name.startswith("01-"):
        continue
    dest=root/"mounted" if portrait else root/"native"/name
    dest.mkdir(parents=True,exist_ok=True)
    args=opts["args"]
    def number(flag):
        return float(args[args.index(flag)+1]) if flag in args else 0.0
    outfit={key:('--'+key in args) for key in ('belt','hood','cargo','cyber')}
    outfit.update(build=opts['build'],stride=number('--stride'),hem=number('--hem'))
    style=number('--stylize') if '--stylize' in args else 0.42
    spec=dict(name=name,stylization=style,hair_length=0.104+0.096*opts['length'],hair=opts['hair'],coat=opts['coat'],outfit=outfit)
    if portrait:
        style=0.15
        spec=dict(name="Guide",skin="#C68D74",hair="#3C241B",stylization=style,
                  portrait_path=(root/"realism/portrait.bscene.json").as_posix())
    with subprocess.Popen([sys.argv[1],'mcp'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True) as p:
        def call(op,**kw):
            msg=dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(name='bleshy_exec',arguments=dict(command=dict(op=op,**kw))))
            p.stdin.write(json.dumps(msg)+'\n')
            p.stdin.flush()
            resp=json.loads(p.stdout.readline())
            result=json.loads(resp['result']['content'][0]['text'])
            if not result.get('ok'):
                raise ValueError((op,result))
            return result['data']
        call('set_lighting_preset',preset='soft_portrait')
        start=time.perf_counter()
        data=call('create_character',**spec)
        assert data['mode']==('base_mesh_derived' if portrait else 'native')
        if portrait:
            call('analyze_asset',name='Guide/wisp_ribbons')
        elapsed=round((time.perf_counter()-start)*1000,2)
        print(name,data['total_triangles'],elapsed,flush=True)
        (dest/'input.json').write_text(json.dumps(dict(spec=spec,triangles=data['total_triangles'],stdio_ms=elapsed,mode=data['mode']),indent=2))
        for view,angle,dist,y in [('hero',0.31,2.915,0.873),('front',0,2.915,0.873),('profile',math.pi/2,2.915,0.873),('rear',math.pi,2.915,0.873),('detail',0.16,0.69,1.612+0.028*style)]:
            call('set_camera',position=[math.sin(angle)*dist,y+dist*0.022,dist*math.cos(angle)],target=[0,y,0],fov_y_deg=36)
            if view=='hero':
                call('save_scene',path=str(dest/'asset.bscene.json'))
                call('export_asset',path=str(dest/'asset.glb'))
                for mode in ('wireframe','depth','world_normals','unlit_base_color'):
                    call('render_view',output_path=str(dest/(mode+'.png')),width=512,height=512,**{'pass':mode})
            call('render_view',output_path=str(dest/(view+'.png')),width=768,height=768,quality='high')
        p.stdin.close()
        p.stdout.read()
        assert p.wait()==0
