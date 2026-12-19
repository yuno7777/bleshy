// Install gltf-validator in out/public, then run this script from the workspace root.
const fs = require('node:fs');
const path = require('node:path');
const out = path.resolve('out/public');
const validator = require(require.resolve('gltf-validator', {paths: [out]}));

(async () => {
    const results = {version: validator.version(), original: {}, rebuilt: {}};
    for (const [index, row] of JSON.parse(fs.readFileSync(path.join(out,'results.json'))).candidate.entries()) {
        if (!row.export) continue;
        for (const [key, name] of [['original','candidate'], ['rebuilt','reexport']]) {
            const file = path.join(out, name, String(index), 'model.glb');
            const {issues} = await validator.validateBytes(fs.readFileSync(file));
            results[key][index] = {
                errors: issues.numErrors,
                warnings: issues.numWarnings,
                codes: [...new Set(issues.messages.filter(m => m.severity < 2).map(m => m.code))]
            };
            if (issues.numErrors && key === 'rebuilt') {
                console.error(index, issues.messages.slice(0, 3));
                process.exitCode = 1;
            }
        }
    }
    fs.writeFileSync(path.join(out,'validation.json'), JSON.stringify(results, null, 2)+'\n');
})();
