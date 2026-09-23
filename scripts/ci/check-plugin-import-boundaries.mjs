#!/usr/bin/env node
/**
 * Dependency hygiene for V2 complete plugin frontend contributions.
 *
 * This is an implementation-interface check, not a source-authority or OS
 * security boundary. P03-P05 replace the precise migration allowances below.
 * Existing V1 development formats keep their unchanged adapter path.
 */
import { existsSync, readFileSync, readdirSync, realpathSync } from 'node:fs';
import { dirname, extname, isAbsolute, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';

const defaultRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const sourceExtensions = ['.ts', '.tsx', '.mts', '.js', '.jsx'];
const publicFrontendModules = new Set([
  'src/formats/frontend/types.ts',
  'src/formats/frontend/pluginCapabilities.ts',
  'src/formats/frontend/catalog.ts',
  'src/formats/frontend/directory.ts',
  'src/formats/frontend/registry.ts',
  'src/formats/frontend/store.ts',
  'src/formats/frontend/bundled.generated.ts',
  'src/formats/frontend/plugins.generated.ts',
]);
const legacyFormatPrivateSource = /^src\/formats\/frontend\/(?:avro|csv|delta|hudi|iceberg|orc|paimon)(?:[A-Z.]|$)/;
const forbiddenWorkspaceModules = new Set([
  'src/workbench/workspaceState.ts',
  'src/workbench/workspaceReducer.ts',
  'src/workbench/useWorkspaceReducer.ts',
]);
const sharedComponentDirectories = new Set([
  'generator', 'plan', 'primitives', 'query', 'quicklook', 'run',
  'sql-editor', 'table',
]);
const sharedWorkbenchComponents = new Set([
  'src/components/workbench/FormatRouteFrame.tsx',
  'src/components/workbench/workerAvailabilityCopy.ts',
  'src/components/workbench/RowsNotice.tsx',
  'src/components/workbench/PaneNavigation.tsx',
  'src/components/workbench/inspectionOutlineModel.ts',
  'src/components/workbench/inspectionNavigationModel.ts',
]);
const sharedWorkbenchHelpers = new Set([
  'src/workbench/inspectionRoute.ts',
  'src/workbench/inspectionPaging.ts',
  'src/workbench/previewScope.ts',
  'src/workbench/parquetColumnPaths.ts',
  'src/workbench/schemaTrace.ts',
]);
const rawNativeApiModules = new Set([
  'src/api/index.ts',
  'src/api/formatOperation.ts',
  'src/api/nativeInspectorApi.ts',
  'src/api/generatorApi.ts',
]);

// Exact pre-P03/P04 imports. A new file or a new forbidden target cannot use
// these allowances. The other seven formats' V1 modules are not scanned.
const temporaryWorkspaceImports = new Map([
  ['src/formats/frontend/types.ts', new Set([
    'src/workbench/workspaceState.ts',
    'src/workbench/useWorkspaceReducer.ts',
  ])],
  ['src/formats/frontend/parquet.ts', new Set(['src/workbench/workspaceState.ts'])],
  ['src/formats/frontend/parquetSessionIO.ts', new Set(['src/workbench/workspaceState.ts'])],
]);
const temporaryNativeApiImports = new Map([
  ['src/formats/frontend/parquet.ts', new Set([
    'src/api/index.ts', 'src/api/formatOperation.ts',
  ])],
  ['src/formats/frontend/parquetSessionIO.ts', new Set(['src/api/index.ts'])],
]);

// The existing Open-only smoke and disposable asset probe deliberately alias
// the default frontend. P06 replaces this with an independently modeled
// conformance plugin and removes these two allowances.
const temporaryPrivateImports = new Map([
  ['parquet-basic:src/formats/frontend/parquetBasic.ts', new Set([
    'src/formats/frontend/parquet.ts',
  ])],
  ['parquet-probe:src/formats/frontend/parquetProbe.ts', new Set([
    'src/formats/frontend/parquet.ts',
  ])],
]);
const temporaryComponentImports = new Map([
  ['parquet-basic', new Set([
    'src/components/parquet/ParquetBasicOpenLoadingStatus.tsx',
  ])],
  ['parquet-probe', new Set([
    'src/components/parquet/ParquetProbeOpenLoadingStatus.tsx',
  ])],
]);

function repositoryPath(root, file) {
  const path = relative(root, file).split(sep).join('/');
  if (path === '..' || path.startsWith('../') || isAbsolute(path)) {
    throw new Error('Plugin source escaped the repository');
  }
  return path;
}

/** Includes type-only imports, re-exports, import type(), and literal imports. */
export function staticModuleSpecifiers(source, file = 'plugin.ts') {
  const kind = file.endsWith('.tsx') || file.endsWith('.jsx') ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
  const parsed = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true, kind);
  const imports = new Set();
  function visit(node) {
    if ((ts.isImportDeclaration(node) || ts.isExportDeclaration(node))
      && node.moduleSpecifier && ts.isStringLiteralLike(node.moduleSpecifier)) {
      imports.add(node.moduleSpecifier.text);
    }
    if (ts.isImportEqualsDeclaration(node)
      && ts.isExternalModuleReference(node.moduleReference)
      && node.moduleReference.expression
      && ts.isStringLiteralLike(node.moduleReference.expression)) {
      imports.add(node.moduleReference.expression.text);
    }
    if (ts.isCallExpression(node) && node.arguments.length === 1
      && ts.isStringLiteralLike(node.arguments[0])
      && (node.expression.kind === ts.SyntaxKind.ImportKeyword
        || (ts.isIdentifier(node.expression) && node.expression.text === 'require'))) {
      imports.add(node.arguments[0].text);
    }
    if (ts.isImportTypeNode(node) && ts.isLiteralTypeNode(node.argument)
      && ts.isStringLiteralLike(node.argument.literal)) {
      imports.add(node.argument.literal.text);
    }
    ts.forEachChild(node, visit);
  }
  visit(parsed);
  return [...imports];
}

function resolveLocalSource(root, importingFile, specifier) {
  let base;
  if (specifier.startsWith('.')) base = resolve(dirname(importingFile), specifier);
  else if (specifier.startsWith('src/')) base = resolve(root, specifier);
  else if (specifier.startsWith('@/')) base = resolve(root, 'src', specifier.slice(2));
  else return null;
  repositoryPath(root, base);
  const candidates = extname(base)
    ? [base, ...(base.endsWith('.js') ? [base.slice(0, -3) + '.ts', base.slice(0, -3) + '.tsx'] : [])]
    : [...sourceExtensions.map(extension => `${base}${extension}`),
      ...sourceExtensions.map(extension => join(base, `index${extension}`))];
  const found = candidates.find(file => existsSync(file));
  if (!found) return null;
  const actual = realpathSync(found);
  repositoryPath(root, actual);
  return actual;
}

function isPluginImplementation(path, pluginId) {
  return sourceExtensions.some(extension => path.endsWith(extension))
    && ((path.startsWith('src/formats/frontend/') && !publicFrontendModules.has(path))
      || path.startsWith('src/components/parquet/')
      || path.startsWith(`src/components/${pluginId}/`));
}

function v2Plugins(root) {
  const directory = join(root, 'plugins/formats');
  return readdirSync(directory, { withFileTypes: true })
    .filter(entry => entry.isDirectory())
    .map(entry => JSON.parse(readFileSync(join(directory, entry.name, 'plugin.json'), 'utf8')))
    .filter(manifest => manifest.schemaVersion === 'prisena-format-plugin-source-v2')
    .sort((a, b) => (a.id === 'parquet' ? -1 : b.id === 'parquet' ? 1 : a.id.localeCompare(b.id)));
}

/** Return stable source-level diagnostics; no plugin implementation is run. */
export function inspectPluginImportBoundaries(root = defaultRoot) {
  root = realpathSync(resolve(root));
  const issues = [];
  const owners = new Map();
  const plugins = v2Plugins(root);
  if (plugins.length === 0) throw new Error('No complete plugin source manifests found');

  function inspect(file, pluginId, seen) {
    const sourcePath = repositoryPath(root, file);
    if (!isPluginImplementation(sourcePath, pluginId) || seen.has(sourcePath)) return;
    seen.add(sourcePath);
    const priorOwner = owners.get(sourcePath);
    if (priorOwner && priorOwner !== pluginId) {
      issues.push(`${pluginId}: ${sourcePath} is private to ${priorOwner}`);
      return;
    }
    owners.set(sourcePath, pluginId);
    const source = readFileSync(file, 'utf8');
    for (const specifier of staticModuleSpecifiers(source, file)) {
      const target = resolveLocalSource(root, file, specifier);
      if (target === null) continue;
      const targetPath = repositoryPath(root, target);
      // Styles and bitmap/vector resources are owned by the bundle audit, not
      // by this TypeScript dependency rule.
      if (!sourceExtensions.some(extension => targetPath.endsWith(extension))) continue;
      if (forbiddenWorkspaceModules.has(targetPath)) {
        if (!temporaryWorkspaceImports.get(sourcePath)?.has(targetPath)) {
          issues.push(`${pluginId}: ${sourcePath} imports global ${targetPath}`);
        }
        continue;
      }
      if (targetPath.startsWith('src/workbench/') && !sharedWorkbenchHelpers.has(targetPath)) {
        issues.push(`${pluginId}: ${sourcePath} imports unscoped Workbench ${targetPath}`);
        continue;
      }
      if (rawNativeApiModules.has(targetPath)) {
        if (!temporaryNativeApiImports.get(sourcePath)?.has(targetPath)) {
          issues.push(`${pluginId}: ${sourcePath} imports raw native API ${targetPath}`);
        }
        continue;
      }
      if (legacyFormatPrivateSource.test(targetPath)) {
        issues.push(`${pluginId}: ${sourcePath} imports another format's private ${targetPath}`);
        continue;
      }
      const componentDirectory = targetPath.match(/^src\/components\/([^/]+)\//)?.[1];
      if (componentDirectory && !sharedComponentDirectories.has(componentDirectory)
        && !sharedWorkbenchComponents.has(targetPath)
        && componentDirectory !== pluginId
        && !(pluginId === 'parquet' && componentDirectory === 'parquet')
        && !temporaryComponentImports.get(pluginId)?.has(targetPath)) {
        issues.push(`${pluginId}: ${sourcePath} imports unowned component ${targetPath}`);
        continue;
      }
      if (!isPluginImplementation(targetPath, pluginId)) continue;
      const targetOwner = owners.get(targetPath);
      if (targetOwner && targetOwner !== pluginId) {
        if (!temporaryPrivateImports.get(`${pluginId}:${sourcePath}`)?.has(targetPath)) {
          issues.push(`${pluginId}: ${sourcePath} imports ${targetOwner}'s private ${targetPath}`);
        }
        continue;
      }
      inspect(target, pluginId, seen);
    }
  }

  // The current public interface itself still names WorkspaceDispatch. Its
  // exact legacy edges are temporary and must disappear with P03.
  const publicTypes = join(root, 'src/formats/frontend/types.ts');
  for (const specifier of staticModuleSpecifiers(readFileSync(publicTypes, 'utf8'), publicTypes)) {
    const target = resolveLocalSource(root, publicTypes, specifier);
    if (target === null) continue;
    const targetPath = repositoryPath(root, target);
    if (forbiddenWorkspaceModules.has(targetPath)
      && !temporaryWorkspaceImports.get('src/formats/frontend/types.ts')?.has(targetPath)) {
      issues.push(`public frontend contract imports global ${targetPath}`);
    }
  }

  for (const plugin of plugins) {
    if (typeof plugin.id !== 'string') throw new Error('Plugin has no identity');
    const seen = new Set();
    for (const entry of [plugin.frontend?.entry, plugin.frontendCapabilities?.entry]) {
      if (typeof entry !== 'string' || !entry.startsWith('src/formats/frontend/')) {
        throw new Error(`${plugin.id} has no frontend source entry`);
      }
      const file = resolve(root, entry);
      repositoryPath(root, file);
      if (!existsSync(file)) throw new Error(`${plugin.id} frontend source is absent`);
      inspect(file, plugin.id, seen);
    }
  }
  return issues.sort();
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const issues = inspectPluginImportBoundaries();
  if (issues.length > 0) {
    for (const issue of issues) process.stderr.write(`${issue}\n`);
    process.exitCode = 1;
  } else {
    process.stdout.write('Complete plugin imports stay within the declared migration boundary\n');
  }
}
