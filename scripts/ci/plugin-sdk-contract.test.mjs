import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { declarationClosure, publicContractSnapshot, sha256 } from './plugin-sdk-contract.mjs';

test('public identity retains every overload and merged declaration with its dependencies', () => {
  const entry = 'sdk.d.ts';
  const declarations = new Map([
    [entry, 'import type { Early } from "./early";\nexport declare function parse(value: Early): string;\nexport declare function parse(value: number): number;\nexport interface Options { first: Early; }\nexport interface Options { last: boolean; }'],
    ['early.d.ts', 'export interface Early { kind: "first"; }'],
  ]);
  const original = declarationClosure(declarations, entry);
  assert(original[entry].includes('parse(value: Early)'));
  assert(original[entry].includes('parse(value: number)'));
  assert(original[entry].includes('first: Early'));
  assert(original[entry].includes('last: boolean'));
  assert(original['early.d.ts'].includes('kind: "first"'));

  const changedOverload = new Map(declarations);
  changedOverload.set(entry, declarations.get(entry).replace('parse(value: Early): string', 'parse(value: Early): boolean'));
  assert.notDeepEqual(declarationClosure(changedOverload, entry), original);
  const changedMerge = new Map(declarations);
  changedMerge.set(entry, declarations.get(entry).replace('first: Early;', 'first?: Early;'));
  assert.notDeepEqual(declarationClosure(changedMerge, entry), original);
  const changedDependency = new Map(declarations);
  changedDependency.set('early.d.ts', 'export interface Early { kind: "changed"; }');
  assert.notDeepEqual(declarationClosure(changedDependency, entry), original);
});

test('local export aliases retain their declarations and unsupported exports fail closed', () => {
  const declarations = new Map([
    ['sdk.d.ts', 'import type { Shape as Imported } from "./shape"; interface Local { value: Imported; } export { Local as Public, Imported };'],
    ['shape.d.ts', 'export interface Shape { value: string; }'],
  ]);
  const original = declarationClosure(declarations, 'sdk.d.ts');
  assert(original['sdk.d.ts'].includes('interface Local'));
  assert(original['sdk.d.ts'].includes('export { Local as Public }'));
  assert(original['sdk.d.ts'].includes('export { Imported }'));
  declarations.set('shape.d.ts', 'export interface Shape { value: number; }');
  assert.notDeepEqual(declarationClosure(declarations, 'sdk.d.ts'), original);
  declarations.set('sdk.d.ts', 'import type { Shape } from "./shape"; export type { Shape } from "./shape"; export interface Port { input: Shape; }');
  const reexport = declarationClosure(declarations, 'sdk.d.ts');
  assert(reexport['sdk.d.ts'].includes('import type { Shape }'));
  assert(reexport['sdk.d.ts'].includes('export { Shape } from "./shape"'));
  for (const source of ['export default function(value: string): string;', 'export * as api from "./shape";']) {
    declarations.set('sdk.d.ts', source);
    assert.throws(() => declarationClosure(declarations, 'sdk.d.ts'), /Unsupported/);
  }
});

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
