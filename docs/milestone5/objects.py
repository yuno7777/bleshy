"""Optional stdio benchmark driver. The Rust engine builds, validates and renders each part."""
import json
import math
import subprocess
import sys
import time
from pathlib import Path

root = Path(__file__).parent
palette = dict(ink='18212C', brass='CC8D35', steel='8295A9', light='EFE3CB',
               blue='286584', rust='BB4930', wood='72452D', moss='346746',
               leaf='7F9E42', sky='79DCE1', tan='C5895E', violet='73487B')


def parts(lines):
    for line in lines:
        fields = line.split()
        if not fields:
            continue
        name, kind, color = fields[:3]
        x,y,z,w,h,d,rx,rz,n,dx,dy,dz,angle = map(float,fields[3:]+[0,0,1,0,0,0,0][len(fields)-9:])
        assert 1 <= n <= 128
        for i in range(int(n)):
            a = math.radians(angle*i)
            px,py = x+i*dx,y+i*dy
            position = [px*math.cos(a)-py*math.sin(a),px*math.sin(a)+py*math.cos(a),z+i*dz]
            q = math.radians(rx)/2
            r = (math.radians(rz)+a)/2
            rotation=[math.sin(q)*math.cos(r),math.sin(q)*math.sin(r),math.cos(q)*math.sin(r),math.cos(q)*math.cos(r)]
            spec = dict(kind='rounded_cube', width=w,height=h,depth=d,radius=min(w,h,d)*0.16,segments=3)
            if min(w,h,d)<0.055:
                spec=dict(kind='box',width=w,height=h,depth=d)
            scale=[1,1,1]
            if kind=='oval':
                spec=dict(kind='uv_sphere',radius=0.5,segments=24,rings=14)
                scale=[w,h,d]
            elif kind=='ring':
                spec=dict(kind='torus',major_radius=w,minor_radius=h,major_segments=44,minor_segments=10)
            elif kind=='drum':
                spec=dict(kind='cylinder',radius=w,height=h,segments=40,capped=True)
            elif kind=='cone':
                spec=dict(kind='truncated_cone',bottom_radius=w,top_radius=d,height=h,segments=24,capped=True)
            elif kind!='panel':
                raise ValueError(kind)
            yield dict(name=f'{name}_{i}',spec=spec,transform=dict(translation=position,rotation=rotation,scale=scale)),color


def generate(name,lines):
    out=Path('out/milestone5/artistic_quality/objects')/name
    out.mkdir(parents=True,exist_ok=True)
    data=dict(name=name,mode='native',parts=[],triangles=0,valid=True)
    with subprocess.Popen([sys.argv[1],'mcp'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True) as proc:
        def call(op,**kwargs):
            cmd=dict(op=op,**kwargs)
            request=dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(name='bleshy_exec',arguments=dict(command=cmd)))
            proc.stdin.write(json.dumps(request)+'\n')
            proc.stdin.flush()
            response=json.loads(proc.stdout.readline())
            result=json.loads(response['result']['content'][0]['text'])
            if not result['ok']:
                raise ValueError((cmd,result))
            return result.get('data')

        start=time.perf_counter()
        ids=[]
        for args,color in parts(lines):
            obj=call('create_primitive',**args)['object_id']
            ids.append(obj)
            call('define_and_assign_material',object_id=obj,name=args['name'],base_color_hex='#'+palette[color],
                 metallic=0.72 if color in ('steel','brass') else 0.03,roughness=0.35 if color in ('steel','brass','sky') else 0.63)
            report=call('validate_mesh',object_id=obj)['report']
            data['triangles']+=report['stats']['triangle_count']
            data['valid'] &= report['valid'] and not report['stats']['non_manifold_edges']
            data['parts'].append(dict(**args,color=color,valid=report['valid']))
        data['build_validate_stdio_ms']=round(1000*(time.perf_counter()-start),2)
        call('set_lighting_preset',preset='studio_product')
        call('frame_camera',view='three_quarter')
        call('save_scene',path=str(out/'asset.bscene.json'))
        call('export_asset',path=str(out/'asset.glb'))
        for view in ['three_quarter','front','left','right','top','back']:
            call('frame_camera',view=view,margin=1.06)
            call('render_view',output_path=str(out/('hero.png' if view=='three_quarter' else view+'.png')),width=640,height=640)
        call('frame_camera',view='three_quarter',margin=1.06)
        for mode in ['world_normals','depth','wireframe','unlit_base_color']:
            call('render_view',output_path=str(out/(mode+'.png')),width=512,height=512,**{'pass':mode})
        for i,obj in enumerate(ids):
            call('define_and_assign_material',object_id=obj,name=f'clay{i}',base_color_hex='#B2ADA3',roughness=0.84)
        call('set_lighting_preset',preset='neutral_inspection')
        call('render_view',output_path=str(out/'clay.png'),width=640,height=640)
        proc.stdin.close()
        proc.stdout.read()
        assert proc.wait()==0
    (out/'input.json').write_text(json.dumps(data,indent=2))
    print(name,data['valid'],data['triangles'],flush=True)


if __name__=='__main__':
    for section in (root/'objects.txt').read_text().split('@')[1:]:
        name,*lines=section.splitlines()
        if len(sys.argv)<3 or name in sys.argv[2:]:
            generate(name,lines)
