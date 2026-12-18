"""Read local ZIP directories and VRM metadata, without extracting archive paths."""
import collections
import hashlib
import json
from pathlib import Path
import struct
import sys
import zipfile

root = Path(sys.argv[1])
out = Path('out/m5/library')
out.mkdir(parents=True, exist_ok=True)
report = {}
limit = 128 * 1024**2

def vrm(raw):
    magic, version, size, length, tag = struct.unpack_from('<4sIIII', raw)
    if (magic,version,size,tag)!=(b'glTF',2,len(raw),0x4e4f534a) or length>16*1024**2:
        raise ValueError('unsupported header')
    d=json.loads(raw[20:20+length])
    nodes=d.get('nodes',[])
    prims=[p for m in d['meshes'] for p in m['primitives']]
    acc=d['accessors']
    verts={p['attributes']['POSITION'] for p in prims}
    vr=d.get('extensions',{}).get('VRM',{})
    meta=vr.get('meta',{})
    bones={b['bone']:b['node'] for b in vr.get('humanoid',{}).get('humanBones',[])}
    sizes=[]
    for im in d.get('images',[]):
        if 'bufferView' not in im:
            sizes.append('unknown')
            continue
        offset=28+length+d['bufferViews'][im['bufferView']].get('byteOffset',0)
        if raw[offset:offset+8]==b'\x89PNG\r\n\x1a\n':
            sizes.append('%dx%d'%struct.unpack_from('>II',raw,offset+16))
        else:
            sizes.append(im.get('mimeType','unknown'))
    return dict(sha256=hashlib.sha256(raw).hexdigest(),bytes=len(raw),license=meta.get('licenseName'),
        terms=meta.get('otherLicenseUrl'),author=meta.get('author'),version=meta.get('version'),
        vertices=sum(acc[v]['count'] for v in verts),
        triangles=sum(acc[p.get('indices',p['attributes']['POSITION'])]['count']//3 for p in prims if p.get('mode',4)==4),
        nodes=len(nodes),mesh_nodes=sum('mesh' in n for n in nodes),primitives=len(prims),
        uv_primitives=sum('TEXCOORD_0' in p['attributes'] for p in prims),
        materials=len(d.get('materials',[])),textures=collections.Counter(sizes),
        joints=[len(s['joints']) for s in d.get('skins',[])],humanoid=bones,
        animations=len(d.get('animations',[])),morph_targets=[max(len(p.get('targets',[])) for p in m['primitives']) for m in d['meshes']],
        lod_extension='MSFT_lod' in d.get('extensionsUsed',[]))

for file in sorted(root.rglob('*')):
    if not file.is_file() or file.is_symlink():
        continue
    entry=report[str(file.relative_to(root))]=dict(bytes=file.stat().st_size)
    if file.suffix.lower()=='.zip':
        with zipfile.ZipFile(file) as z:
            entry['types']=collections.Counter(Path(i.filename).suffix.lower() for i in z.infolist() if not i.is_dir())
            (out/(file.stem+'.json')).write_text(json.dumps([(i.filename,i.file_size,i.CRC) for i in z.infolist()]))
            for info in z.infolist():
                if info.file_size>limit or info.file_size>100*info.compress_size:
                    continue
                if info.filename.endswith('.vrm'):
                    data=z.read(info)
                    entry['model']=vrm(data)
                if info.filename.endswith('LICENSE.md') and info.file_size<65536:
                    entry['license_header']=z.read(info).decode('utf-8-sig').splitlines()[:3]
    elif file.suffix.lower()=='.vrm' and file.stat().st_size<=limit:
        entry['model']=vrm(file.read_bytes())
    if 'model' in entry:
        print(file.name, {k:v for k,v in entry['model'].items() if k not in ('sha256','author','humanoid')})
Path(__file__).with_name('local_inventory.json').write_text(json.dumps(report,indent=2)+'\n')
