"""Isolated local CPU feasibility probe. Requires the pinned checkout and weights."""
import sys, os, shutil, hashlib, time, json, subprocess
from pathlib import Path
import psutil
from PIL import Image
os.environ.update(HF_HUB_OFFLINE='1',TORCH_FORCE_WEIGHTS_ONLY_LOAD='1')
root=Path('out/m6')
weights=root/'tripo-weights'
source=root/'TripoSR'
if subprocess.check_output(['git','-C',source,'rev-parse','HEAD'],text=True).strip()!='107cefdc244c39106fa830359024f6a2f1c78871':
    raise ValueError('unexpected checkout')
for name,digest in [('config.yaml','74ca708ce086bf68e97709ea6b3d91f14717921c04691e84043f0eb8fcc68e62'),('model.ckpt','429e2c6b22a0923967459de24d67f05962b235f79cde6b032aa7ed2ffcd970ee')]:
    with (weights/name).open('rb') as f:
        if hashlib.file_digest(f,'sha256').hexdigest()!=digest: raise ValueError(name)
adapter=root/'cpuadapter'/'tsr'
shutil.copytree(source/'tsr',adapter,dirs_exist_ok=True)
def patch(file,before,after):
    p=adapter/file
    text=p.read_text(encoding='utf8')
    if before not in text: raise ValueError(file)
    p.write_text(text.replace(before,after),encoding='utf8')
patch('utils.py','import rembg','')
patch('utils.py','image = rembg.remove','import rembg\n        image = rembg.remove')
patch('models/isosurface.py','from torchmcubes import marching_cubes','''def marching_cubes(grid,level):
    from skimage.measure import marching_cubes as mc
    v,f,_,_=mc(grid.numpy(),level=level)
    return torch.from_numpy(v[:,::-1].copy()),torch.from_numpy(f.copy().astype('int64'))''')
sys.path.insert(0,str(adapter.parent.resolve()))
import torch
from tsr.system import TSR
from omegaconf import OmegaConf
torch.set_num_threads(5)
start=time.perf_counter()
cfg=OmegaConf.load(weights/'config.yaml')
OmegaConf.resolve(cfg)
model=TSR(cfg)
model.load_state_dict(torch.load(weights/'model.ckpt',weights_only=True,map_location='cpu',mmap=True),assign=True)
model.eval()
model.renderer.set_chunk_size(8192)
src=root/'masked.png'
rgba=Image.open(src).convert('RGBA')
img=Image.new('RGB',rgba.size,(128,128,128))
img.paste(rgba,mask=rgba.getchannel('A'))
ready=time.perf_counter()
with torch.inference_mode():
    codes=model([img],device='cpu')
    mid=time.perf_counter()
    mesh=model.extract_mesh(codes,True,resolution=96,threshold=25.)[0]
    end=time.perf_counter()
    # TripoSR uses Z up. Map its front (+X) to glTF +Z.
    mesh.apply_transform([[0,1,0,0],[0,0,1,0],[1,0,0,0],[0,0,0,1]])
    if mesh.volume < 0: mesh.invert()
    mesh.export(root/'neural.glb')
report=dict(device='cpu',threads=5,input=src.as_posix(),resolution=96,triangles=len(mesh.faces),watertight=bool(mesh.is_watertight),components=len(mesh.split(only_watertight=False)),load_s=ready-start,inference_s=mid-ready,extraction_s=end-mid,peak_mib=psutil.Process().memory_info().peak_wset/2**20)
print(report)
Path(__file__).with_name('tripo.json').write_text(json.dumps(report,indent=2)+'\n')
