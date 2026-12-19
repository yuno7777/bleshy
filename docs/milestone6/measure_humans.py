"""Read local VRM joint proportions. No geometry or textures leave the archives."""
from pathlib import Path
from zipfile import ZipFile
import json, struct
import numpy as np

def measure(stream):
    magic,version,_,size,typ=struct.unpack('<4sIII4s',stream.read(20))
    if (magic,version,typ)!=(b'glTF',2,b'JSON') or size>32*1024**2:
        raise ValueError('expected bounded GLB2 JSON chunk')
    g=json.loads(stream.read(size))
    bones={b['bone']: b['node'] for b in g['extensions']['VRM']['humanoid']['humanBones']}
    nodes=g['nodes']
    parents={child:i for i,node in enumerate(nodes) for child in node.get('children',[])}
    def world(i):
        node=nodes[i]
        if 'matrix' in node:
            m=np.array(node['matrix']).reshape((4,4)).T
        else:
            x,y,z,w=node.get('rotation',[0,0,0,1])
            cross=np.array([[0,-z,y],[z,0,-x],[-y,x,0]])
            m=np.eye(4)
            m[:3,:3]=(np.eye(3)+2*(w*cross+cross@cross))@np.diag(node.get('scale',[1]*3))
            m[:3,3]=node.get('translation',[0]*3)
        return world(parents[i])@m if i in parents else m
    pos=lambda name:world(bones[name])[:3,3]
    feet=(pos('leftFoot')+pos('rightFoot'))/2
    span=np.linalg.norm(pos('leftUpperArm')-pos('rightUpperArm'))
    height=np.linalg.norm(pos('head')-feet)
    return dict(shoulder_to_ankle_head=round(float(span/height),5))

if __name__=='__main__':
    folder=Path.home()/'Downloads'/'assetss'
    for path in sorted(folder.glob('Business*.zip')):
        with ZipFile(path) as archive:
            for name in archive.namelist():
                if name.lower().endswith('.vrm'):
                    with archive.open(name) as f: print(path.stem,measure(f))
    with (folder/'Sendagaya Shino.vrm').open('rb') as f: print('Sendagaya',measure(f))
