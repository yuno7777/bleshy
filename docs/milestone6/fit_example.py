"""Re-use an independently authored assembly with explicit landmarks and names."""
from reference_trial import root,session,save
from pathlib import Path
import json, sys
path=Path('out/aster/aster.bscene.json')
roles={}
for obj in json.loads(path.read_text())['objects'].values():
    key=obj['name']
    if key.startswith(('Aster/cranium','Aster/ear','Aster/eyelid')):
        roles[key]='skin'
    elif key.startswith(('Aster/iris','Aster/brow','Aster/sclera','Aster/mouth','Aster/swept','bang_','tail_','pin_','bow_','temple_')):
        roles[key]='preserve'
folder=root/'fitted'
folder.mkdir(exist_ok=True)
with session(sys.argv[1] if len(sys.argv)>1 else root/'candidate.exe') as call:
    result=call('generate_asset',intent='anime explorer in purple field coat',shoulder_ratio=0.16569,
        portrait_path=str(path),head_fit=dict(neck=[0,1.44,0],crown=[0,1.774,0],forward=[0,0,1],roles=roles))
    print(result)
    save(call,folder)
