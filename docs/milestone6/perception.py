"""Isolated CPU probes, explicit local checkpoints. No network, no engine dependency."""
import json,time,sys,os,hashlib
from pathlib import Path
os.environ['HF_HUB_OFFLINE']='1'
import psutil,torch,numpy as np
from PIL import Image
from transformers import AutoImageProcessor,AutoModel,AutoModelForDepthEstimation
torch.set_num_threads(4)
root=Path('out/m6')
task=sys.argv[1]
assert task in ['dino','depth']
folder=root/task
meta=(folder/'.cache/huggingface/download/model.safetensors.metadata').read_text().splitlines()
digest=hashlib.sha256((folder/'model.safetensors').read_bytes()).hexdigest()
assert digest==meta[1]
start=time.perf_counter()
processor=AutoImageProcessor.from_pretrained(folder,local_files_only=True,use_fast=False)
model=(AutoModel if task=='dino' else AutoModelForDepthEstimation).from_pretrained(folder,local_files_only=True,use_safetensors=True).eval()
stats=dict(revision=meta[0],digest=digest,torch=torch.__version__,load_ms=round((time.perf_counter()-start)*1000,1),device='cpu',times_ms=[])
def predict(im):
    start=time.perf_counter()
    with torch.inference_mode():
        result=model(**processor(images=im,return_tensors='pt'))
    stats['times_ms'].append(round((time.perf_counter()-start)*1000,1))
    return result
def read(i,view):
    return Image.open(root/'baseline'/f'{i:02}'/(view+'.png')).convert('RGB')
ids=[1,7,9,11,13,15]
if task=='dino':
    def embeddings(view):
        v=torch.cat([predict(read(i,view)).last_hidden_state[:,0] for i in ids])
        return torch.nn.functional.normalize(v)
    sims=embeddings('front')@embeddings('three_quarter').T
    stats.update(ids=ids,similarities=sims.numpy().round(4).tolist(),correct=int((sims.argmax(1)==torch.arange(len(ids))).sum()))
else:
    stats['flip']={}
    for i in ids:
        im=read(i,'three_quarter')
        a,b=[predict(v).predicted_depth[0].numpy() for v in (im,im.transpose(Image.Transpose.FLIP_LEFT_RIGHT))]
        assert np.isfinite(a).all() and np.ptp(a)>0
        stats['flip'][i]=round(float(np.corrcoef(a.flatten(),b[:,::-1].flatten())[0,1]),4)
        Image.fromarray(((a-a.min())/np.ptp(a)*255).astype('uint8')).save(root/f'depth-{i}.png')
stats['peak_rss_mib']=round(psutil.Process().memory_info().peak_wset/1048576,2)
Path(__file__).with_name(task+'.json').write_text(json.dumps(stats,indent=2)+'\n')
print(stats)
