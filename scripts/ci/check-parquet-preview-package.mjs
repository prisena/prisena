import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const platformRoot = process.argv[2];
assert(platformRoot, 'prepared platform root is required');
const packageRoot = join(platformRoot, 'packages', 'plugin-parquet');
const catalog = JSON.parse(readFileSync(join(packageRoot, 'operation-catalog.json'), 'utf8'));
const functions = new Set(catalog.operations.map(operation => operation.functionId));
for (const required of ['parquet.open', 'parquet.preview', 'parquet.schema']) {
  assert(functions.has(required), `Preview package lost ${required}`);
}
for (const unavailable of ['parquet.query', 'parquet.generate']) {
  assert(!functions.has(unavailable), `Preview package unexpectedly exposed ${unavailable}`);
}
assert(!existsSync(join(platformRoot, 'packages', 'plugin-parquet-verifier')),
  'Unselected verifier package survived staging replacement');
process.stdout.write('Parquet Preview package retains reads without Query or Generate\n');
