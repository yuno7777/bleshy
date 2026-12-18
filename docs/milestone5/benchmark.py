from pathlib import Path
import json, sys, subprocess, time, statistics, math
root=Path('out/milestone5/artistic_quality')
output=Path(__file__).parent
data={}
for key,folder in [('baseline',Path('out/m5/base')),('suite',root)]:
    rows=json.loads((folder/'reports/assets_summary.json').read_text())['assets']
    data[key]=[]
    for r in rows:
        v,p=r['validation'],r['performance']
        data[key].append(dict(id=r['id'],valid=v['all_valid'],degenerate=v['degenerate_triangles'],nonmanifold=v['non_manifold_edges'],triangles=v['effective_instanced_triangles'],generation_ms=p['generation_ms'],render_ms=p['hero_1080p_render']['render_duration_ms'],working_mib=p['process_ram_mib'],export_ms=p['export_glb_and_native_ms']))
    print(key,sum(x['valid'] for x in data[key]),sum(x['degenerate'] for x in data[key]))
    for metric in ('generation_ms','render_ms','working_mib'):
        vals=[x[metric] for x in data[key][:20]]
        print(metric,min(vals),max(vals))
data['characters']=json.loads((root/'studies/stats.json').read_text())
data['native']=[json.loads(f.read_text()) for f in sorted((root/'native').glob('*/input.json'))]
data['objects']=[{k:v for k,v in json.loads(f.read_text()).items() if k!='parts'} for f in sorted((root/'objects').glob('*/input.json'))]
data['cpu']={}
for study in ['studies/04-coat/portrait.glb','objects/10-watch/asset.glb']:
    for n in (256,512):
        runs=[]
        for _ in range(11):
            start=time.perf_counter()
            meta=json.loads(subprocess.check_output([sys.argv[1],'render',str(root/study),'--backend','cpu','--width',str(n),'--height',str(n),'--out',f'out/m5/cpu-{Path(study).parent.name}-{n}.png']))['metadata']
            assert meta['backend']=='cpu_tile_raster'
            runs.append(dict(render_ms=meta['render_duration_ms'],wall_ms=round(1000*(time.perf_counter()-start),3)))
        data['cpu'][f'{study}-{n}']=runs
        print(study,n,[(k,round(statistics.median(r[k] for r in runs[1:]),2),round(max(r[k] for r in runs[1:]),2)) for k in runs[0]])
(output/'telemetry.json').write_text(json.dumps(data,indent=2)+'\n')
