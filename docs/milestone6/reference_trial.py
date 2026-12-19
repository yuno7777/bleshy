"""Local reference selection and one-part edit. Run separately from the frozen pilot."""
from pathlib import Path
import json, subprocess, time, os, argparse
from contextlib import contextmanager

root=Path('out/m6')
@contextmanager
def session(exe, **process_options):
    with subprocess.Popen([exe,'mcp'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,**process_options) as p:
        def call(op,**kwargs):
            msg=dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(name='bleshy_exec',arguments=dict(command=dict(op=op,**kwargs))))
            p.stdin.write(json.dumps(msg)+'\n')
            p.stdin.flush()
            raw=json.loads(p.stdout.readline())
            data=json.loads(raw['result']['content'][0]['text'])
            if not data['ok']: raise ValueError(data.get('error'))
            return data.get('data')
        try: yield call
        finally:
            p.stdin.close()
            try: p.wait(timeout=6)
            except subprocess.TimeoutExpired: p.kill()

def save(call,folder):
    call('frame_camera',view='three_quarter',margin=1.12)
    call('save_scene',path=str(folder/'scene.bscene.json'))
    call('export_asset',path=str(folder/'scene.glb'))
    call('render_view',backend='cpu_only',width=384,height=384,output_path=str(folder/'preview.png'))

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--engine',default=str(root/'candidate.exe'))
    parser.add_argument('--draft',type=Path)
    parser.add_argument('--reference',type=Path,default=root/'baseline/11/front.png')
    parser.add_argument('--options',nargs='+',default=['wood chair','blue couch','radio','orange truck','red gate'])
    parser.add_argument('--part',help='exact part name to recolor, defaults to first mesh sorted by name')
    parser.add_argument('--color',default='#A02B4B')
    parser.add_argument('--cuda',action='store_true')
    args=parser.parse_args()
    folder=root/('refined' if args.draft else 'selected')
    folder.mkdir(exist_ok=True)
    if args.draft:
        with session(args.engine) as call:
            print(call('import_neural_draft',source_model='stabilityai/TripoSR',path=str(args.draft),target_triangles_per_mesh=30000))
            save(call,folder)
        return
    os.environ['HF_HUB_OFFLINE']='1'
    import torch,psutil
    from PIL import Image
    from transformers import AutoImageProcessor,AutoModel
    torch.set_num_threads(4)
    device='cuda' if args.cuda else 'cpu'
    start=time.perf_counter()
    processor=AutoImageProcessor.from_pretrained(root/'dino',local_files_only=True,use_fast=False)
    model=AutoModel.from_pretrained(root/'dino',local_files_only=True,use_safetensors=True).eval().to(device)
    @torch.inference_mode()
    def feature(path):
        with Image.open(path) as im:
            tensor=processor(images=im.convert('RGB'),return_tensors='pt').to(device)
        return torch.nn.functional.normalize(model(**tensor).last_hidden_state[:,0])
    ref=feature(args.reference)
    scores=[]
    for i,intent in enumerate(args.options):
        path=folder/f'option-{i}.png'
        with session(args.engine) as call:
            call('generate_asset',intent=intent,max_triangles=100000)
            call('frame_camera',view='three_quarter',margin=1.12)
            call('render_view',backend='cpu_only',width=384,height=384,output_path=str(path))
        scores.append(float((ref@feature(path).T).item()))
    choice=args.options[scores.index(max(scores))]
    with session(args.engine) as call:
        call('generate_asset',intent=choice,max_triangles=100000)
        call('save_scene',path=str(folder/'before.bscene.json'))
        objects=json.loads((folder/'before.bscene.json').read_text())['objects']
        part=next(o for o in sorted(objects.values(),key=lambda o:o['name']) if o.get('mesh') and (args.part is None or o['name']==args.part))
        call('define_and_assign_material',object_id=part['id'],name='Berry',base_color_hex=args.color)
        save(call,folder)
        after=json.loads((folder/'scene.bscene.json').read_text())['objects']
        changed=[key for key,o in objects.items() if o['material_overrides']!=after[key]['material_overrides']]
        assert changed==[part['id']]
    result=dict(device=device,options=args.options,scores=scores,choice=choice,changed=part['name'],seconds=time.perf_counter()-start,python_peak_mib=psutil.Process().memory_info().peak_wset/2**20)
    print(result)
    (folder/'result.json').write_text(json.dumps(result,indent=2)+'\n')

if __name__=='__main__':main()
