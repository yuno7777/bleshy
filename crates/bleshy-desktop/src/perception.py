"""Embedded, isolated reference worker. Reads one JSON request from stdin."""
import sys, json, os, hashlib
from pathlib import Path
job=json.load(sys.stdin)
out=Path(sys.argv[1])
os.environ.update(HF_HUB_OFFLINE='1',TRANSFORMERS_OFFLINE='1')
def analyze():
    import torch
    from PIL import Image
    from transformers import AutoImageProcessor, AutoModel, AutoModelForDepthEstimation
    import numpy as np
    torch.set_num_threads(4)
    folder=Path(job['pack'])
    depth=job['render'] is None
    digest='3152477ce0d8d6978d76b995120de97cb5b928701fd0f817769f59e249a16b70' if depth else 'ae1e99fcefd534ed978cdeb8326f08030c96e28b7a81ffcbc98a857c84d14be1'
    with (folder/'model.safetensors').open('rb') as f:
        if hashlib.file_digest(f,'sha256').hexdigest()!=digest:
            raise ValueError('Choose the qualified Depth Anything V2 Small pack.' if depth else 'Choose the qualified DINOv2 Small pack.')
    processor=AutoImageProcessor.from_pretrained(folder,local_files_only=True,use_fast=False)
    model=(AutoModelForDepthEstimation if depth else AutoModel).from_pretrained(folder,local_files_only=True,use_safetensors=True).eval()
    @torch.inference_mode()
    def predict(path):
        with Image.open(path,formats=['PNG','JPEG']) as img:
            if img.width*img.height>16777216: raise ValueError('Reference exceeds 16 megapixels.')
            return model(**processor(images=img.convert('RGB'),return_tensors='pt'))
    ref=predict(job['reference'])
    if depth:
        a=ref.predicted_depth[0].numpy()
        if not np.isfinite(a).all() or np.ptp(a)==0: raise ValueError('No usable depth contrast.')
        Image.fromarray(((a-a.min())/np.ptp(a)*255).astype('uint8')).save(out/'depth.png')
        return {'Analysis':'Relative depth added. Lighter areas are closer.'}
    sim=torch.nn.functional.cosine_similarity(ref.last_hidden_state[:,0],predict(job['render']).last_hidden_state[:,0])
    return {'Analysis':f'DINOv2 visual similarity {sim.item():.3f} on a scale from -1 to 1. This measures appearance, not geometry.'}
try:
    result=analyze()
except (ImportError,FileNotFoundError):
    result={'Failed':'Check the Python environment, model directory and reference file.'}
except Exception as exc:
    result={'Failed':str(exc)[:240]}
(out/'reply.json').write_text(json.dumps(result),encoding='utf8')
