#!/usr/bin/env node
/**
 * Dependency hygiene for plugin frontend modules and Generator options
 * (ADR-0155 decision 5).
 *
 * This is an implementation-interface check, not a source-authority or OS
 * security boundary. A plugin's frontend module (its custom block renderers
 * and SQL defaults) and its Generator options import only their own sources
 * and components, public contract modules and the shared presentation
 * directories; no plugin reads Workbench state or raw native APIs.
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
  'src/formats/frontend/directoryVocabulary.ts',
  'src/formats/frontend/registry.ts',
  'src/formats/frontend/store.ts',
  'src/formats/frontend/manifests.generated.ts',
  'src/formats/frontend/plugins.generated.ts',
  // The Inspection Document path (ADR-0155 decision 5) is shared framework:
  // any plugin may decode documents and declare renderers of its own kinds.
  'src/formats/frontend/documentModel.ts',
  'src/formats/frontend/documentPlugin.ts',
  'src/formats/generator/types.ts',
  'src/formats/generator/registry.ts',
  'src/formats/generator/bundled.generated.ts',
]);
const forbiddenWorkspaceModules = new Set([
  'src/workbench/workspaceState.ts',
  'src/workbench/workspaceReducer.ts',
  'src/workbench/useWorkspaceReducer.ts',
]);
const sharedComponentDirectories = new Set([
  'document', 'generator', 'plan', 'primitives', 'query', 'quicklook', 'run',
  'sql-editor', 'table',
]);
const sharedWorkbenchComponents = new Set([
  'src/components/workbench/workerAvailabilityCopy.ts',
]);
/** No Workbench module is a plugin's to import: a plugin reads through its render input. */
const sharedWorkbenchHelpers = new Set([]);
const rawNativeApiModules = new Set([
  'src/api/index.ts',
  'src/api/formatOperation.ts',
  'src/api/nativeInspectorApi.ts',
  'src/api/generatorApi.ts',
]);

function isRawNativePackage(specifier) {
  return specifier === '@tauri-apps/api' || specifier.startsWith('@tauri-apps/api/')
    || /^@tauri-apps\/plugin-[^/]+(?:\/|$)/.test(specifier);
}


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
    if (ts.isCallExpression(node) && node.arguments.length > 0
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
    && (((path.startsWith('src/formats/frontend/') || path.startsWith('src/formats/generator/'))
        && !publicFrontendModules.has(path))
      || path.startsWith('src/i18n/plugins/')
      || path.startsWith(`src/components/${pluginId}/`));
}

function isSharedPresentationSource(path) {
  const directory = path.match(/^src\/components\/([^/]+)\//)?.[1];
  return sharedComponentDirectories.has(directory) || sharedWorkbenchComponents.has(path);
}

/** Every declared plugin that contributes a frontend module or Generator options, in identity order. */
function frontendPlugins(root) {
  const directory = join(root, 'plugins/formats');
  const manifests = readdirSync(directory, { withFileTypes: true })
    .filter(entry => entry.isDirectory())
    .map(entry => JSON.parse(readFileSync(join(directory, entry.name, 'plugin.json'), 'utf8')));
  if (manifests.length === 0) throw new Error('No plugin source manifests found');
  const unknown = manifests.find(manifest => manifest.schemaVersion !== 'prisena-format-plugin-source-v4');
  if (unknown) throw new Error(`${unknown.id} is not a prisena-format-plugin-source-v4 manifest`);
  return manifests
    .filter(manifest => (manifest.frontend ?? null) !== null || (manifest.generator ?? null) !== null)
    .sort((a, b) => a.id.localeCompare(b.id));
}

/** Return stable source-level diagnostics; no plugin implementation is run. */
export function inspectPluginImportBoundaries(root = defaultRoot) {
  root = realpathSync(resolve(root));
  const issues = [];
  const owners = new Map();
  // A plugin with neither compiles no frontend source, so it has nothing to check.
  const plugins = frontendPlugins(root);

  function inspect(file, pluginId, seen) {
    const sourcePath = repositoryPath(root, file);
    const implementation = isPluginImplementation(sourcePath, pluginId);
    if ((!implementation && !isSharedPresentationSource(sourcePath)) || seen.has(sourcePath)) return;
    seen.add(sourcePath);
    if (implementation) {
      const priorOwner = owners.get(sourcePath);
      if (priorOwner && priorOwner !== pluginId) {
        issues.push(`${pluginId}: ${sourcePath} is private to ${priorOwner}`);
        return;
      }
      owners.set(sourcePath, pluginId);
    }
    const source = readFileSync(file, 'utf8');
    for (const specifier of staticModuleSpecifiers(source, file)) {
      if (isRawNativePackage(specifier)) {
        issues.push(`${pluginId}: ${sourcePath} imports raw native API ${specifier}`);
        continue;
      }
      const target = resolveLocalSource(root, file, specifier);
      if (target === null) continue;
      const targetPath = repositoryPath(root, target);
      // Styles and bitmap/vector resources are owned by the bundle audit, not
      // by this TypeScript dependency rule.
      if (!sourceExtensions.some(extension => targetPath.endsWith(extension))) continue;
      if (rawNativeApiModules.has(targetPath)) {
        issues.push(`${pluginId}: ${sourcePath} imports raw native API ${targetPath}`);
        continue;
      }
      if (!implementation) {
        // Follow only the already allowed presentation directories to catch
        // native API forwarding. Their host-owned dependencies (for example
        // native hover) remain outside this plugin-interface check.
        if (isSharedPresentationSource(targetPath)) inspect(target, pluginId, seen);
        continue;
      }
      const catalogOwner = targetPath.match(/^src\/i18n\/plugins\/([^/.]+)(?:\/|\.)/)?.[1];
      if (catalogOwner && catalogOwner !== pluginId) {
        issues.push(`${pluginId}: ${sourcePath} imports unowned message catalog ${targetPath}`);
        continue;
      }
      if (forbiddenWorkspaceModules.has(targetPath)) {
        issues.push(`${pluginId}: ${sourcePath} imports global ${targetPath}`);
        continue;
      }
      if (targetPath.startsWith('src/workbench/') && !sharedWorkbenchHelpers.has(targetPath)) {
        issues.push(`${pluginId}: ${sourcePath} imports unscoped Workbench ${targetPath}`);
        continue;
      }
      const componentDirectory = targetPath.match(/^src\/components\/([^/]+)\//)?.[1];
      if (componentDirectory && !sharedComponentDirectories.has(componentDirectory)
        && !sharedWorkbenchComponents.has(targetPath)
        && componentDirectory !== pluginId) {
        issues.push(`${pluginId}: ${sourcePath} imports unowned component ${targetPath}`);
        continue;
      }
      if (isSharedPresentationSource(targetPath)) {
        inspect(target, pluginId, seen);
        continue;
      }
      if (!isPluginImplementation(targetPath, pluginId)) continue;
      const targetOwner = owners.get(targetPath);
      if (targetOwner && targetOwner !== pluginId) {
        issues.push(`${pluginId}: ${sourcePath} imports ${targetOwner}'s private ${targetPath}`);
        continue;
      }
      inspect(target, pluginId, seen);
    }
  }

  // Keep checking the public interface even if selected plugin traversal
  // changes; legacy Workspace projections live outside this file.
  const publicTypes = join(root, 'src/formats/frontend/types.ts');
  for (const specifier of staticModuleSpecifiers(readFileSync(publicTypes, 'utf8'), publicTypes)) {
    const target = resolveLocalSource(root, publicTypes, specifier);
    if (target === null) continue;
    const targetPath = repositoryPath(root, target);
    if (forbiddenWorkspaceModules.has(targetPath)) {
      issues.push(`public frontend contract imports global ${targetPath}`);
    }
  }

  for (const plugin of plugins) {
    if (typeof plugin.id !== 'string') throw new Error('Plugin has no identity');
    const seen = new Set();
    const entries = [
      ...((plugin.frontend ?? null) === null ? [] : [[plugin.frontend.entry, 'src/formats/frontend/']]),
      ...((plugin.generator ?? null) === null ? [] : [[plugin.generator.entry, 'src/formats/generator/']]),
    ];
    for (const [entry, directory] of entries) {
      if (typeof entry !== 'string' || !entry.startsWith(directory)) {
        throw new Error(`${plugin.id} names a source entry outside ${directory}`);
      }
      const file = resolve(root, entry);
      repositoryPath(root, file);
      if (!existsSync(file)) throw new Error(`${plugin.id} source entry ${entry} is absent`);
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
    process.stdout.write('Plugin frontend and Generator imports stay within their plugin boundaries\n');
  }
}
