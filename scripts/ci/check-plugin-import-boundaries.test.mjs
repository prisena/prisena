import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import {
  inspectPluginImportBoundaries,
  staticModuleSpecifiers,
} from './check-plugin-import-boundaries.mjs';

const PARQUET = 'plugins/formats/parquet';
const SECOND = 'plugins/formats/second';

function fixture() {
  const root = mkdtempSync(join(tmpdir(), 'prisena-plugin-imports-'));
  function write(path, content) {
    const target = join(root, path);
    mkdirSync(join(target, '..'), { recursive: true });
    writeFileSync(target, content);
  }
  /** Entries are relative to the plugin's directory. */
  function plugin(id, entry, generator) {
    write(`plugins/formats/${id}/plugin.json`, JSON.stringify({
      schemaVersion: 'prisena-format-plugin-source-v11', id,
      frontend: { entry }, generator: generator === undefined ? null : { entry: generator },
    }));
  }
  /** A plugin that compiles no frontend at all. */
  function headlessPlugin(id) {
    write(`plugins/formats/${id}/plugin.json`, JSON.stringify({
      schemaVersion: 'prisena-format-plugin-source-v11', id,
    }));
  }
  write('src/formats/frontend/types.ts', 'export type Context = string;\n');
  for (const name of ['workspaceState', 'workspaceReducer', 'useWorkspaceReducer']) {
    write(`src/workbench/${name}.ts`, 'export type Existing = string;\n');
  }
  plugin('parquet', 'frontend/parquet.ts', 'generator/parquet.ts');
  write(`${PARQUET}/frontend/parquet.ts`, 'export const frontend = {};\n');
  write(`${PARQUET}/generator/parquet.ts`, 'export const generator = {};\n');
  plugin('second', 'frontend/second.ts');
  write(`${SECOND}/frontend/second.ts`, 'export const frontend = {};\n');
  return { root, write, plugin, headlessPlugin, close: () => rmSync(root, { recursive: true, force: true }) };
}

test('finds type-only aliases, re-exports and literal dynamic imports', () => {
  assert.deepEqual(staticModuleSpecifiers(`
    import type { Existing as Alias } from '../../workbench/useWorkspaceReducer.js';
    export { Existing as Other } from '@/workbench/workspaceState';
    const helper = import('./secondHelper');
  `), [
    '../../workbench/useWorkspaceReducer.js',
    '@/workbench/workspaceState',
    './secondHelper',
  ]);
});

test('the public plugin contract cannot import Workspace state or dispatch', () => {
  const f = fixture();
  try {
    for (const name of ['workspaceState', 'useWorkspaceReducer']) {
      f.write('src/formats/frontend/types.ts',
        `import type { Existing } from "../../workbench/${name}"; export type Context = Existing;\n`);
      assert(inspectPluginImportBoundaries(f.root).some(issue =>
        issue.includes(`public frontend contract imports global src/workbench/${name}.ts`)));
    }
  } finally {
    f.close();
  }
});

test('a new plugin frontend cannot import global state through aliases or a local helper', () => {
  const f = fixture();
  try {
    assert.deepEqual(inspectPluginImportBoundaries(f.root), []);
    f.write(`${SECOND}/frontend/second.ts`, `
      import type { Existing as Alias } from '../../../../src/workbench/useWorkspaceReducer.js';
      export { Existing as Other } from '@/workbench/workspaceState';
      const helper = import('./secondHelper');
    `);
    f.write(`${SECOND}/frontend/secondHelper.ts`,
      'export { Existing } from "src/workbench/workspaceReducer";\n');
    const issues = inspectPluginImportBoundaries(f.root);
    assert.equal(issues.length, 3);
    assert(issues.some(issue => issue.includes('second.ts imports global src/workbench/useWorkspaceReducer.ts')));
    assert(issues.some(issue => issue.includes('second.ts imports global src/workbench/workspaceState.ts')));
    assert(issues.some(issue => issue.includes('secondHelper.ts imports global src/workbench/workspaceReducer.ts')));
  } finally {
    f.close();
  }
});

test("another plugin cannot take a plugin's directory", () => {
  const f = fixture();
  try {
    f.write(`${SECOND}/frontend/second.ts`,
      'export { frontend } from "../../parquet/frontend/parquet";\n');
    assert(inspectPluginImportBoundaries(f.root).some(issue =>
      issue.includes(`second: ${SECOND}/frontend/second.ts imports parquet's private ${PARQUET}/frontend/parquet.ts`)));
  } finally {
    f.close();
  }
});

test('shared code reaches a plugin only through the generated registration', () => {
  const f = fixture();
  try {
    f.write('src/formats/frontend/plugins.generated.ts',
      'export { frontend } from "../../../plugins/formats/parquet/frontend/parquet";\n');
    f.write('src/formats/generator/bundled.generated.ts',
      'export { generator } from "../../../plugins/formats/parquet/generator/parquet";\n');
    assert.deepEqual(inspectPluginImportBoundaries(f.root), []);
    f.write('src/workbench/quickLook.ts',
      'export { frontend } from "../../plugins/formats/parquet/frontend/parquet";\n');
    assert.deepEqual(inspectPluginImportBoundaries(f.root), [
      `shared src/workbench/quickLook.ts imports plugin parquet's ${PARQUET}/frontend/parquet.ts`,
    ]);
  } finally {
    f.close();
  }
});

test('a plugin names entries inside its own directory', () => {
  const f = fixture();
  try {
    f.plugin('second', 'src/formats/frontend/second.ts');
    assert.throws(() => inspectPluginImportBoundaries(f.root), /second names a source entry outside its frontend\//);
    f.plugin('second', 'frontend/../../parquet/frontend/parquet.ts');
    assert.throws(() => inspectPluginImportBoundaries(f.root), /second names a source entry outside its frontend\//);
  } finally {
    f.close();
  }
});

test('a plugin imports the public contract, not framework internals', () => {
  const f = fixture();
  try {
    f.write('src/formats/frontend/documentModel.ts', 'export const decode = () => null;\n');
    f.write('src/formats/frontend/native.ts', 'export const nativePlugins = [];\n');
    f.write(`${SECOND}/frontend/second.ts`,
      'export { decode } from "../../../../src/formats/frontend/documentModel";\n');
    assert.deepEqual(inspectPluginImportBoundaries(f.root), []);
    f.write(`${SECOND}/frontend/second.ts`,
      'export { nativePlugins } from "../../../../src/formats/frontend/native";\n');
    assert.deepEqual(inspectPluginImportBoundaries(f.root), [
      `second: ${SECOND}/frontend/second.ts imports framework internal src/formats/frontend/native.ts`,
    ]);
  } finally {
    f.close();
  }
});

test('plugin-owned components are checked and foreign components are refused', () => {
  const f = fixture();
  try {
    f.write(`${SECOND}/frontend/second.ts`,
      'export { Widget } from "../../../../src/components/second/Widget";\n');
    f.write('src/components/second/style.css', '.widget { display: block; }\n');
    f.write('src/components/second/Widget.tsx',
      'import "./style.css"; export const Widget = 1;\n');
    assert.deepEqual(inspectPluginImportBoundaries(f.root), []);
    f.write('src/components/second/Widget.tsx',
      'import type { Existing } from "../../workbench/workspaceState"; export const Widget = 1;\n');
    assert(inspectPluginImportBoundaries(f.root).some(issue =>
      issue.includes('src/components/second/Widget.tsx imports global src/workbench/workspaceState.ts')));

    f.write(`${SECOND}/frontend/second.ts`,
      'export { Widget } from "../../../../src/components/foreign/Widget";\n');
    f.write('src/components/foreign/Widget.tsx', 'export const Widget = 1;\n');
    assert(inspectPluginImportBoundaries(f.root).some(issue =>
      issue.includes('second.ts imports unowned component src/components/foreign/Widget.tsx')));
  } finally {
    f.close();
  }
});

test('a new plugin cannot sidestep its scoped context through raw APIs or Workbench modules', () => {
  const f = fixture();
  try {
    f.write('src/api/index.ts', 'export const inspectorApi = {};\n');
    f.write('src/workbench/internalReader.ts', 'export const read = () => null;\n');
    f.write(`${SECOND}/frontend/second.ts`, `
      import { inspectorApi } from '../../../../src/api';
      import { read } from '../../../../src/workbench/internalReader';
      export const frontend = { inspectorApi, read };
    `);
    const issues = inspectPluginImportBoundaries(f.root);
    assert(issues.some(issue => issue.includes('second.ts imports raw native API src/api/index.ts')));
    assert(issues.some(issue => issue.includes('second.ts imports unscoped Workbench src/workbench/internalReader.ts')));
  } finally {
    f.close();
  }
});

test('a plugin cannot import the bare Tauri invoke API', () => {
  const f = fixture();
  try {
    f.write(`${SECOND}/frontend/second.ts`,
      'import { invoke } from "@tauri-apps/api/core"; export const frontend = { invoke };\n');
    assert.deepEqual(inspectPluginImportBoundaries(f.root), [
      `second: ${SECOND}/frontend/second.ts imports raw native API @tauri-apps/api/core`,
    ]);
  } finally { f.close(); }
});

test('Tauri packages stay outside plugin implementations across static import forms', () => {
  const f = fixture();
  try {
    const cases = [
      ['@tauri-apps/api', 'import * as native from "@tauri-apps/api";'],
      ['@tauri-apps/api/event', 'export { listen } from "@tauri-apps/api/event";'],
      ['@tauri-apps/api/core', 'const native = import("@tauri-apps/api/core");'],
      ['@tauri-apps/api/core', 'const native = import("@tauri-apps/api/core", { with: { type: "json" } });'],
      ['@tauri-apps/api/core', 'const native = require("@tauri-apps/api/core");'],
      ['@tauri-apps/api/core', 'import native = require("@tauri-apps/api/core");'],
      ['@tauri-apps/api/core', 'import type { Channel } from "@tauri-apps/api/core";'],
      ['@tauri-apps/api/core', 'export type { Channel } from "@tauri-apps/api/core";'],
      ['@tauri-apps/api/core', 'type Native = typeof import("@tauri-apps/api/core");'],
      ['@tauri-apps/plugin-fs', 'export * from "@tauri-apps/plugin-fs";'],
      ['@tauri-apps/plugin-shell', 'const shell = import("@tauri-apps/plugin-shell");'],
      ['@tauri-apps/plugin-dialog', 'const dialog = require("@tauri-apps/plugin-dialog");'],
      ['@tauri-apps/plugin-fs/watch', 'import "@tauri-apps/plugin-fs/watch";'],
    ];
    for (const [specifier, source] of cases) {
      f.write(`${PARQUET}/generator/parquet.ts`, source);
      assert.deepEqual(inspectPluginImportBoundaries(f.root), [
        `parquet: ${PARQUET}/generator/parquet.ts imports raw native API ${specifier}`,
      ], source);
    }
    f.write(`${PARQUET}/generator/parquet.ts`, `
      import { useState } from 'react';
      import { jsx } from 'react/jsx-runtime';
      import { tableFromIPC } from 'apache-arrow';
      export const generator = { useState, jsx, tableFromIPC };
    `);
    assert.deepEqual(inspectPluginImportBoundaries(f.root), []);
  } finally { f.close(); }
});

test('shared presentation barrels cannot forward native access to a plugin', () => {
  const f = fixture();
  try {
    f.write(`${SECOND}/frontend/second.ts`,
      'export { invoke } from "../../../../src/components/primitives/bridge";\n');
    f.write('src/components/primitives/bridge.ts', 'export { invoke } from "./nativeBridge";\n');
    f.write('src/components/primitives/nativeBridge.ts', `
      export { invoke } from '@tauri-apps/api/core';
      export * from './bridge';
    `);
    assert.deepEqual(inspectPluginImportBoundaries(f.root), [
      'second: src/components/primitives/nativeBridge.ts imports raw native API @tauri-apps/api/core',
    ]);

    f.write('src/api/formatOperation.ts', 'export const invoke = () => null;\n');
    f.write('src/components/primitives/nativeBridge.ts',
      'export { invoke } from "../../api/formatOperation";\n');
    assert.deepEqual(inspectPluginImportBoundaries(f.root), [
      'second: src/components/primitives/nativeBridge.ts imports raw native API src/api/formatOperation.ts',
    ]);

    // Shared host presentation can own native affordances. Checking a
    // plugin's allowed components must not audit every host dependency.
    f.write(`${SECOND}/frontend/second.ts`,
      'export { Widget } from "../../../../src/components/primitives/nativeBridge";\n');
    f.write('src/components/primitives/nativeBridge.ts', `
      import { nativeHover } from '../../api/nativeHover';
      export const Widget = () => { nativeHover.show(); return null; };
    `);
    f.write('src/api/nativeHover.ts', `
      import { invoke } from '@tauri-apps/api/core';
      export const nativeHover = { show: () => invoke('update_native_hover') };
    `);
    assert.deepEqual(inspectPluginImportBoundaries(f.root), []);
  } finally { f.close(); }
});

test('Generator options cannot alias another plugin frontend or its components', () => {
  const f = fixture();
  const MINIMAL = 'plugins/formats/parquet-minimal';
  try {
    f.plugin('parquet-minimal', 'frontend/parquetMinimal.ts', 'generator/parquetMinimal.ts');
    f.write('src/components/parquet-minimal/MinimalStatus.tsx', 'export const Status = () => null;\n');
    f.write('src/components/parquet/DefaultStatus.tsx', 'export const Status = () => null;\n');
    f.write(`${MINIMAL}/frontend/parquetMinimal.ts`, 'export const frontend = {};\n');
    f.write(`${MINIMAL}/generator/parquetMinimal.ts`, `
      import { Status } from '../../../../src/components/parquet-minimal/MinimalStatus';
      export const generator = { Status };
    `);
    assert.deepEqual(inspectPluginImportBoundaries(f.root), []);
    f.write(`${MINIMAL}/frontend/parquetMinimal.ts`,
      'export { frontend } from "../../parquet/frontend/parquet";\n');
    f.write(`${MINIMAL}/generator/parquetMinimal.ts`, `
      import { Status } from '../../../../src/components/parquet/DefaultStatus';
      import type { Existing } from '../../../../src/workbench/workspaceState';
      export const generator = { Status };
    `);
    const issues = inspectPluginImportBoundaries(f.root);
    assert(issues.some(issue => issue.includes(
      `parquet-minimal: ${MINIMAL}/frontend/parquetMinimal.ts imports parquet's private ${PARQUET}/frontend/parquet.ts`)));
    assert(issues.some(issue => issue.includes(
      'parquetMinimal.ts imports unowned component src/components/parquet/DefaultStatus.tsx')));
    assert(issues.some(issue => issue.includes(
      `${MINIMAL}/generator/parquetMinimal.ts imports global src/workbench/workspaceState.ts`)));
  } finally {
    f.close();
  }
});

test('a plugin frontend imports no Workbench module at all', () => {
  const f = fixture();
  try {
    f.write('src/workbench/inspectionRoute.ts', 'export const route = 1;\n');
    f.write(`${SECOND}/frontend/second.ts`,
      'export { route } from "../../../../src/workbench/inspectionRoute";\n');
    assert(inspectPluginImportBoundaries(f.root).some(issue =>
      issue.includes('second.ts imports unscoped Workbench src/workbench/inspectionRoute.ts')));
  } finally { f.close(); }
});

test("a plugin's message catalog is its own and imports nothing global", () => {
  const f = fixture();
  try {
    f.write(`${SECOND}/plugin.json`, JSON.stringify({
      schemaVersion: 'prisena-format-plugin-source-v11', id: 'second',
      frontend: { entry: 'frontend/second.ts' }, messages: { entry: 'i18n/en.ts' },
    }));
    f.write(`${SECOND}/i18n/en.ts`, 'export const messages = { "second.title": "Second" };');
    f.write(`${PARQUET}/i18n/en.ts`, 'export const messages = { "parquet.title": "Parquet" };');
    f.write(`${SECOND}/frontend/second.ts`, 'export { messages } from "../i18n/en";');
    assert.deepEqual(inspectPluginImportBoundaries(f.root), []);
    f.write(`${SECOND}/frontend/second.ts`, 'export { messages } from "../../parquet/i18n/en";');
    assert(inspectPluginImportBoundaries(f.root).some(issue =>
      issue.includes(`second: ${SECOND}/frontend/second.ts imports parquet's private ${PARQUET}/i18n/en.ts`)));
    f.write(`${SECOND}/frontend/second.ts`, 'export const frontend = {};\n');
    // The catalog is checked as an entry, resolved from its own directory.
    f.write(`${SECOND}/i18n/en.ts`, 'export type { Existing } from "../../../../src/workbench/workspaceState";');
    assert.deepEqual(inspectPluginImportBoundaries(f.root), [
      `second: ${SECOND}/i18n/en.ts imports global src/workbench/workspaceState.ts`,
    ]);
    // The generated catalog registration is the shared code that reaches it.
    f.write('src/i18n/plugins.generated.ts', 'export { messages } from "../../plugins/formats/second/i18n/en";\n');
    f.write(`${SECOND}/i18n/en.ts`, 'export const messages = { "second.title": "Second" };');
    assert.deepEqual(inspectPluginImportBoundaries(f.root), []);
  } finally { f.close(); }
});

test('a plugin without a frontend has no frontend source to check', () => {
  const f = fixture();
  try {
    f.headlessPlugin('csv-probe');
    assert.deepEqual(inspectPluginImportBoundaries(f.root), []);
  } finally { f.close(); }
});

test('a manifest from another schema generation is refused instead of skipped', () => {
  const f = fixture();
  try {
    f.write('plugins/formats/stale/plugin.json', JSON.stringify({
      schemaVersion: 'prisena-format-plugin-source-v8', id: 'stale',
      frontend: { entry: 'frontend/stale.ts' },
    }));
    assert.throws(() => inspectPluginImportBoundaries(f.root), /stale is not a prisena-format-plugin-source-v11 manifest/);
  } finally { f.close(); }
});

test('component ownership follows the plugin identity with no format special case', () => {
  const f = fixture();
  try {
    f.write('src/components/parquet/Shared.tsx', 'export const Shared = 1;\n');
    f.write(`${PARQUET}/frontend/parquet.ts`, 'export { Shared } from "../../../../src/components/parquet/Shared";\n');
    assert.deepEqual(inspectPluginImportBoundaries(f.root), []);
    f.write(`${SECOND}/frontend/second.ts`, 'export { Shared } from "../../../../src/components/parquet/Shared";\n');
    assert(inspectPluginImportBoundaries(f.root).some(issue =>
      issue.includes('second.ts imports unowned component src/components/parquet/Shared.tsx')));
  } finally { f.close(); }
});
