import { lstatSync, readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
export function checkWireContracts(root) {
  const sources = join(root, 'plugins/formats');
  for (const entry of readdirSync(sources, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const path = join(sources, entry.name);
    const source = JSON.parse(readFileSync(join(path, 'plugin.json'), 'utf8'));
    if (source.schemaVersion !== 'prisena-format-plugin-source-v2') continue;
    const file = join(path, 'wire-contract.json');
    const stat = lstatSync(file);
    if (!stat.isFile() || stat.isSymbolicLink() || stat.size > 1024 * 1024) throw new Error(`Invalid private contract for ${source.id}`);
    const contract = JSON.parse(readFileSync(file, 'utf8'));
    if (contract.schemaVersion !== 'prisena-plugin-wire-contract-v1' || contract.pluginId !== source.id
      || Object.keys(contract).sort().join() !== ['schemaVersion','pluginId','operations','semantics'].sort().join()
      || typeof contract.semantics !== 'object' || contract.semantics === null) throw new Error(`Private contract identity mismatch for ${source.id}`);
    const expected = source.functions.map(id => `${id}.v1`).sort();
    if (Object.keys(contract.operations).sort().join() !== expected.join()) throw new Error(`Private contract operations mismatch for ${source.id}`);
    for (const key of expected) {
      const value = contract.operations[key];
      if (typeof value.semanticsRevision !== 'string' || !value.semanticsRevision
        || value.request?.type !== 'object' || value.result?.type !== 'object') throw new Error(`Incomplete private contract ${source.id}:${key}`);
    }
  }
}
