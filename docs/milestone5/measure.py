import hashlib, json, pathlib, subprocess, sys

root = pathlib.Path(__file__).parent
report = {}
for asset in json.loads((root / 'references.json').read_text()):
    path = pathlib.Path(asset['local'])
    if hashlib.sha256(path.read_bytes()).hexdigest() != asset['sha256']:
        raise ValueError(asset['name'])
    with subprocess.Popen([sys.argv[1], 'mcp'], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, text=True) as p:
        def cmd(operation, **kwargs):
            data = dict(jsonrpc='2.0', id=1, method='tools/call', params=dict(
                name='bleshy_exec', arguments=dict(command=dict(op=operation, **kwargs))))
            p.stdin.write(json.dumps(data)+'\n')
            p.stdin.flush()
            r = json.loads(p.stdout.readline())
            result = json.loads(r['result']['content'][0]['text'])
            if not result['ok']:
                raise ValueError(result)
            return result['data']

        cmd('import_asset', path=str(path))
        objects = cmd('inspect_scene')['objects']
        metrics = []
        for obj in objects:
            if not obj['triangles']:
                continue
            data = cmd('analyze_asset', object_id=obj['id'])
            if data['blockout']:
                cmd(**dict(operation=data['blockout']['op'],
                           **{k:v for k,v in data['blockout'].items() if k!='op'}))
            metrics.append({k:v for k,v in data.items()
                            if k not in ('object_id','parent','first_materials')})
        assert metrics, asset['name']
        report[asset['name']] = metrics
        print(asset['name'], len(metrics))
        p.stdin.close()
        p.stdout.read()
        assert p.wait() == 0
(root/'measurements.json').write_text(json.dumps(report, indent=2)+'\n')
