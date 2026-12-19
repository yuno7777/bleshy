// Install gltf-validator in out/public, then run this script from the workspace root.
const fs = require('node:fs');
const path = require('node:path');
const out = path.resolve(process.argv[2]);
const validator = require(require.resolve('gltf-validator', {paths: [path.resolve('out/public')]}));

(async () => {
    const results = {version: validator.version(), original: {}, workflows: {}};
    async function validate(file, group, key) {
        const {issues} = await validator.validateBytes(fs.readFileSync(file));
        results[group][key] = {
            errors: issues.numErrors,
            warnings: issues.numWarnings,
            codes: [...new Set(issues.messages.filter(m => m.severity < 2).map(m => m.code))]
        };
        if (issues.numErrors) {
            console.error(file, issues.messages.slice(0, 3));
            process.exitCode = 1;
        }
    }
    const trial = JSON.parse(fs.readFileSync(path.join(out, 'results.json')));
    for (const [index, row] of trial.rows.entries()) {
        if (row.export) await validate(path.join(out, String(index), 'model.glb'), 'original', index);
    }
    for (const name of fs.readdirSync(out).filter(name => name.endsWith('.glb'))) {
        await validate(path.join(out, name), 'workflows', name);
    }
    fs.writeFileSync(path.join(out,'validation.json'), JSON.stringify(results, null, 2)+'\n');
})();
