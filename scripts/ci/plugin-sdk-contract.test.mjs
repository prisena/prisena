import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { publicContractSnapshot, sha256 } from './plugin-sdk-contract.mjs';

test('public identity follows referenced declarations, not renderers, comments or build digests', () => {
  const root = mkdtempSync(join(tmpdir(), 'prisena-sdk-contract-'));
  const put = (path, text) => { const full=join(root,path); mkdirSync(join(full,'..'),{recursive:true}); writeFileSync(full,text); };
  try {
    put('tsconfig.app.json', JSON.stringify({ compilerOptions: { strict:true, target:'ES2022', module:'ESNext', moduleResolution:'Bundler' } }));
    put('plugins/contracts/parquet-frontend-semantics-v2.json', '{"revision":"scope-v1"}');
    put('src/formats/frontend/index.ts', 'export * from "./shape"; export * from "./renderer";');
    put('src/formats/frontend/shape.ts', 'export interface Shape { value: string }');
    put('src/formats/frontend/renderer.ts', 'export const privateLabel = "old label";');
    put('src/formats/frontend/completePlugin.ts', 'import type { Shape } from "./index"; export function consume(x: Shape): Shape { return x }');
    const original = publicContractSnapshot(root);
    assert(!original.includes('renderer.d.ts'));
    put('src/formats/frontend/renderer.ts', 'export const privateLabel = "different label";');
    put('src/formats/frontend/completePlugin.ts', '/** Documentation-only edit. */\nimport type { Shape } from "./index"; export function consume(x: Shape): Shape { const result=x; return result }');
    assert.equal(publicContractSnapshot(root), original);
    put('src/formats/frontend/shape.ts', 'export interface Shape { value: number }');
    assert.notEqual(sha256(publicContractSnapshot(root)), sha256(original));
    put('plugins/contracts/parquet-frontend-semantics-v2.json', '{"revision":"scope-v2"}');
    assert.notEqual(sha256(publicContractSnapshot(root)), sha256(original));
    const a='a'.repeat(64), b='b'.repeat(64);
    put('src/formats/frontend/completePlugin.ts', 'export { artifactDigest } from "../../../src-tauri/resources/format-plugins/formatPluginStartup.generated";');
    put('src-tauri/resources/format-plugins/formatPluginStartup.generated.ts', `export const artifactDigest = "${a}";`);
    const digestA = publicContractSnapshot(root);
    put('src-tauri/resources/format-plugins/formatPluginStartup.generated.ts', `export const artifactDigest = "${b}";`);
    assert.equal(publicContractSnapshot(root), digestA);
    put('src/formats/frontend/completePlugin.ts', `export type Literal = "${a}";`);
    const literalA = publicContractSnapshot(root);
    put('src/formats/frontend/completePlugin.ts', `export type Literal = "${b}";`);
    assert.notEqual(publicContractSnapshot(root), literalA);
  } finally { rmSync(root,{recursive:true,force:true}); }
});
