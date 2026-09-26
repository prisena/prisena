#!/usr/bin/env node
// Exercise a previously absent plugin in a disposable local clone. No source
// or generated file in the caller's checkout is edited by this acceptance gate.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync, mkdirSync, cpSync, lstatSync, readlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const output = resolve(process.argv[2] ?? join(tmpdir(), 'prisena-parquet-plugin-insertion.json'));
const prepare = process.argv.includes('--prepare');
const includeWorkingTree = process.argv.includes('--working-tree');
const checkout = mkdtempSync(join(tmpdir(), 'prisena-parquet-plugin-insertion-'));
const cargoTarget = process.env.CARGO_TARGET_DIR ?? join(root, 'target');

function run(command, args, cwd = checkout, extraEnv = {}) {
  const env = { ...process.env, CARGO_TARGET_DIR: cargoTarget, ...extraEnv };
  if (extraEnv.CARGO_TARGET_DIR === null) delete env.CARGO_TARGET_DIR;
  const result = spawnSync(command, args, { cwd, encoding: 'utf8',
    env,
    maxBuffer: 32 * 1024 * 1024 });
  if (result.error || result.status !== 0) {
    throw new Error(`${command} ${args.join(' ')} failed in ${cwd}:\n${(result.stderr || result.stdout || String(result.error)).slice(-6000)}`);
  }
  return result.stdout;
}

function overlayWorkingTree() {
  const patch = run('git', ['diff', '--binary', 'HEAD'], root);
  const applied = spawnSync('git', ['apply', '--binary', '--allow-empty', '-'], {
    cwd: checkout, input: patch, encoding: 'utf8', maxBuffer: 32 * 1024 * 1024,
  });
  if (applied.status !== 0) throw new Error(`Cannot snapshot working-tree patch: ${applied.stderr}`);
  for (const path of run('git', ['ls-files', '--others', '--exclude-standard', '-z'], root).split('\0').filter(Boolean)) {
    mkdirSync(dirname(join(checkout, path)), { recursive: true });
    cpSync(join(root, path), join(checkout, path), { dereference: false });
  }
}

function sourceSnapshot() {
  const paths = run('git', ['ls-files', '--cached', '--others', '--exclude-standard', '-z']).split('\0').filter(Boolean);
  return Object.fromEntries([...new Set(paths)].sort().flatMap(path => {
    const full = join(checkout, path);
    let stat;
    try { stat = lstatSync(full); } catch { return []; }
    const bytes = stat.isSymbolicLink() ? Buffer.from(readlinkSync(full)) : readFileSync(full);
    return [[path, createHash('sha256').update(bytes).digest('hex')]];
  }));
}

function write(relative, content) {
  const path = join(checkout, relative);
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, content);
}

/** A disposable plugin modeled on the independent Open-only contribution. */
function renamedProbe(source) {
  return source
    .replaceAll('parquet-basic', 'parquet-probe')
    .replaceAll('parquet.basic', 'parquet.probe')
    .replaceAll('ParquetBasic', 'ParquetProbe')
    .replaceAll('parquetBasic', 'parquetProbe')
    .replaceAll('PARQUET_BASIC', 'PARQUET_PROBE')
    .replaceAll('basicModel', 'probeModel')
    .replaceAll('"basic-', '"probe-');
}

function addProbe() {
  const source = JSON.parse(readFileSync(join(checkout, 'plugins/formats/parquet-basic/plugin.json')));
  source.id = 'parquet-probe';
  source.native.workerGroupId = 'prisena.plugin.parquet-probe.v1';
  source.open.order = 91;
  source.native.adapter = {
    entry: 'crates/prisena-default-worker/src/parquet_probe_adapter.rs',
    factory: 'ParquetProbeAdapter',
  };
  source.frontend = { entry: 'src/formats/frontend/parquetProbe.ts', moduleExport: 'parquetProbeFrontendModule' };
  source.frontendCapabilities = { entry: 'src/formats/frontend/parquetProbeCapabilities.ts', moduleExport: 'parquetProbeCapabilities' };
  write('plugins/formats/parquet-probe/wire-contract.json', renamedProbe(readFileSync(join(checkout, 'plugins/formats/parquet-basic/wire-contract.json'), 'utf8')));
  write('plugins/formats/parquet-probe/plugin.json', `${JSON.stringify(source, null, 2)}\n`);
  // The probe copies the independent Open-only plugin's own frontend and
  // native adapter; it aliases no default module, so neither the import gate
  // nor the native build needs an allowance for it.
  write('src/formats/frontend/parquetProbe.ts', renamedProbe(readFileSync(
    join(checkout, 'src/formats/frontend/parquetBasic.ts'), 'utf8')));
  write('src/formats/frontend/parquetProbeCapabilities.ts', renamedProbe(readFileSync(
    join(checkout, 'src/formats/frontend/parquetBasicCapabilities.ts'), 'utf8')));
  write('crates/prisena-default-worker/src/parquet_probe_adapter.rs', renamedProbe(readFileSync(
    join(checkout, 'crates/prisena-default-worker/src/parquet_basic_adapter.rs'), 'utf8')));
  write('src/components/parquet-probe/ParquetProbeOpenLoadingStatus.tsx', `import type { PluginOpenLoadingPresentation } from "../../formats/frontend/pluginCapabilities";
import { Spinner } from "../primitives/Spinner";
import "./parquet-probe-loading.css";
const badge = new URL("./parquet-probe-badge.svg", import.meta.url).href;
export function ParquetProbeOpenLoadingStatus({ phase, message, state }: PluginOpenLoadingPresentation) {
  return <div className="parquet-probe-open-loading" data-state={state}>
    <img src={badge} alt="" aria-hidden="true" /><Spinner />
    <strong>{phase}</strong><p>{message}</p>
  </div>;
}
`);
  write('src/components/parquet-probe/parquet-probe-loading.css', '.parquet-probe-open-loading { display: flex; align-items: center; gap: 8px; border-left: 3px solid #6a55ee; }\n.parquet-probe-open-loading img { width: 18px; height: 18px; }\n');
  const rects = Array.from({ length: 160 }, (_, i) => `<rect x="${i % 16}" y="${Math.floor(i / 16)}" width="1" height="1" fill="#6a55ee" />`).join('');
  write('src/components/parquet-probe/parquet-probe-badge.svg', `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16">${rects}</svg>`);
  write('build-configs/parquet-extension-probe.json', `${JSON.stringify({
    schemaVersion: 'prisena-build-selection-v2', plugins: ['parquet', 'parquet-probe'],
    formats: [], query: true, generate: ['parquet'],
  }, null, 2)}\n`);
}

function artifacts(name) {
  const directory = join(checkout, '.scratch', name, 'assets');
  const files = readdirSync(directory).map(file => ({ file,
    bytes: readFileSync(join(directory, file)) }));
  const javascript = files.filter(item => item.file.endsWith('.js'))
    .map(item => item.bytes.toString()).join('\n');
  const css = files.filter(item => item.file.endsWith('.css'))
    .map(item => item.bytes.toString()).join('\n');
  const svg = files.filter(item => item.file.includes('parquet-probe-badge') && item.file.endsWith('.svg'));
  return { javascript, css, svg,
    inventory: files.map(item => ({ path: item.file, bytes: item.bytes.length,
      sha256: createHash('sha256').update(item.bytes).digest('hex') })).sort((a, b) => a.path.localeCompare(b.path)) };
}

function assertClosure(snapshot, selected) {
  assert.equal(snapshot.javascript.includes('parquet-probe'), selected, 'plugin identity leaked or was removed');
  assert.equal(snapshot.javascript.includes('parquet-probe-open-loading'), selected, 'plugin JS closure');
  assert.equal(snapshot.css.includes('parquet-probe-open-loading'), selected, 'plugin CSS closure');
  assert.equal(snapshot.svg.length === 1, selected, 'plugin resource closure');
}

const probeFiles = [
  'plugins/formats/parquet-probe',
  'src/formats/frontend/parquetProbe.ts',
  'src/formats/frontend/parquetProbeCapabilities.ts',
  'src/components/parquet-probe',
  'crates/prisena-default-worker/src/parquet_probe_adapter.rs',
  'build-configs/parquet-extension-probe.json',
];
const generatedFiles = new Set([
  'src/buildSelection.ts', 'src/formats/frontend/plugins.generated.ts',
  'src-tauri/resources/format-plugins/formatPluginStartup.generated.ts',
  'crates/prisena-format-plugin-host/src/compiled_plugins.generated.json',
  'crates/prisena-default-worker/src/plugin_factories.generated.rs',
]);

try {
  const revision = run('git', ['rev-parse', 'HEAD'], root).trim();
  run('git', ['clone', '--shared', '--quiet', '--no-checkout', root, checkout], root);
  run('git', ['checkout', '--quiet', '--detach', revision]);
  if (includeWorkingTree) overlayWorkingTree();
  symlinkSync(resolve(root, 'node_modules'), join(checkout, 'node_modules'));
  const baseline = sourceSnapshot();
  addProbe();
  run('bun', ['run', 'format-plugins:write']);
  run('bun', ['run', 'format-plugins:check']);
  run('bun', ['run', 'plugin-imports:check']);
  run('bun', ['run', 'typecheck']);
  const inserted = sourceSnapshot();
  const changed = [...new Set([...Object.keys(baseline), ...Object.keys(inserted)])]
    .filter(path => baseline[path] !== inserted[path]);
  assert(changed.every(path => generatedFiles.has(path) || probeFiles.some(file => path === file || path.startsWith(`${file}/`))),
    `adding a plugin edited hand-written host code: ${changed.join(', ')}`);
  const factories = readFileSync(join(checkout,
    'crates/prisena-default-worker/src/plugin_factories.generated.rs'), 'utf8');
  assert(factories.includes('prisena.plugin.parquet-probe.v1'), 'native factory omitted the new process');
  assert(factories.includes('#[path = "parquet_probe_adapter.rs"]')
    && factories.includes('ParquetProbeAdapter::new'), 'native factory did not compile the probe adapter');
  assert(!/prisena_plugin = "parquet-probe"[^\n]*\n[^\n]*parquet_adapter\.rs/.test(factories),
    'probe package would compile the default adapter');
  const compiled = JSON.parse(readFileSync(join(checkout,
    'crates/prisena-format-plugin-host/src/compiled_plugins.generated.json')));
  assert(compiled.some(plugin => plugin.pluginId === 'parquet-probe'), 'native compiled inventory omitted the plugin');

  const vite = join(checkout, 'node_modules/.bin/vite');
  run(vite, ['build', '--outDir', '.scratch/extension-default']);
  run(vite, ['build', '--outDir', '.scratch/extension-selected'], checkout,
    { PRISENA_BUILD_CONFIG: 'build-configs/parquet-extension-probe.json' });
  const before = artifacts('extension-default');
  const selected = artifacts('extension-selected');
  assertClosure(before, false);
  assertClosure(selected, true);
  run('bun', ['build', 'scripts/check-selected-frontend-bundle.ts', '--target=node',
    '--packages=external', '--outfile=.scratch/extension-audit.mjs']);
  run('node', ['.scratch/extension-audit.mjs'], checkout,
    { PRISENA_EXTENSION_PROBE_CONFIG: join(checkout, 'build-configs/parquet-extension-probe.json') });
  const plan = run('bun', ['run', 'prisena:plan', '--', '--profile', 'dev', '--config',
    'build-configs/parquet-extension-probe.json'], checkout, { CARGO_TARGET_DIR: null });
  assert(plan.includes('prisena.plugin.parquet-probe.v1'), 'native plan omitted probe process');
  if (prepare) {
    run('bun', ['run', 'prisena:prepare', '--', '--profile', 'dev', '--config',
      'build-configs/parquet-extension-probe.json'], checkout, { CARGO_TARGET_DIR: null });
    assert(existsSync(join(checkout, '.scratch/format-build/staging/active/format-plugins/macos-aarch64/packages/plugin-parquet-probe')),
      'staged native probe package is absent');
  }

  for (const path of probeFiles) rmSync(join(checkout, path), { recursive: true, force: true });
  run('bun', ['run', 'format-plugins:write']);
  run('bun', ['run', 'format-plugins:check']);
  run('bun', ['run', 'plugin-imports:check']);
  assert.deepEqual(sourceSnapshot(), baseline,
    'removing the plugin did not restore its exact initial source snapshot');
  run(vite, ['build', '--outDir', '.scratch/extension-removed']);
  const removed = artifacts('extension-removed');
  assertClosure(removed, false);
  assert.deepEqual(removed.inventory, before.inventory,
    'unselected and removed frontend artifacts differ');
  if (prepare) {
    run('bun', ['run', 'prisena:prepare', '--', '--profile', 'dev', '--config',
      'build-configs/default.json'], checkout, { CARGO_TARGET_DIR: null });
    assert(!existsSync(join(checkout, '.scratch/format-build/staging/active/format-plugins/macos-aarch64/packages/plugin-parquet-probe')),
      'removed native probe package remained staged');
  }
  const report = { revision, workingTreeIncluded: includeWorkingTree,
    baselineSourceSha256: createHash('sha256').update(JSON.stringify(baseline)).digest('hex'), changedWhenInserted: changed, preparedNativePackage: prepare,
    default: before.inventory, selected: selected.inventory, removed: removed.inventory };
  writeFileSync(output, `${JSON.stringify(report, null, 2)}\n`);
  process.stdout.write(`Parquet plugin insertion/removal passed; report: ${output}\n`);
} finally {
  if (process.env.PRISENA_KEEP_EXTENSION_PROBE !== '1') rmSync(checkout, { recursive: true, force: true });
  else process.stderr.write(`Kept disposable extension checkout: ${checkout}\n`);
}
