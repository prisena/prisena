import { checkWireContracts } from './plugin-wire-contracts.mjs';
/** Declaration-only SDK fingerprinting. Never imports or evaluates plugin code. */
import { readFileSync, writeFileSync, existsSync } from 'node:fs';
import { resolve, relative, dirname, posix } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';
import ts from 'typescript';

export const repositoryRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
export const snapshotPath = 'plugins/contracts/parquet-frontend-v2.generated.json';
export function canonical(value) {
  if (Array.isArray(value)) return value.map(canonical);
  if (value && typeof value === 'object') return Object.fromEntries(Object.keys(value).sort().map(key => [key, canonical(value[key])]));
  return value;
}
export function sha256(value) { return createHash('sha256').update(value).digest('hex'); }
export function declarationClosure(declarations, entry) {
  const parsed = new Map();
  const visiting = new Set();
  const printer = ts.createPrinter({ newLine: ts.NewLineKind.LineFeed, removeComments: true });
  const resolveImport = (from, specifier) => {
    if (!specifier.startsWith('.')) return null;
    const base = posix.normalize(posix.join(posix.dirname(from), specifier));
    const found = [base.replace(/\.(?:ts|tsx|js)$/, '.d.ts'), `${base}.d.ts`, `${base}/index.d.ts`].find(key => declarations.has(key));
    if (!found) throw new Error(`Unresolved SDK declaration ${from}: ${specifier}`);
    return found;
  };
  function module(path) {
    if (parsed.has(path)) return parsed.get(path);
    const text = declarations.get(path);
    if (text === undefined) throw new Error(`Missing declaration ${path}`);
    const source = ts.createSourceFile(path, text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
    const data = { source, definitions: new Map(), imports: new Map(), exports: new Map(), stars: [], selected: new Set(), imported: new Set(), forwarded: new Map() };
    parsed.set(path, data);
    const define = (name, statement) => {
      const statements = data.definitions.get(name) ?? new Set();
      statements.add(statement);
      data.definitions.set(name, statements);
    };
    for (const statement of source.statements) {
      if (ts.isImportDeclaration(statement)) {
        const spec = statement.moduleSpecifier.text;
        const clause = statement.importClause;
        if (clause?.name) data.imports.set(clause.name.text, { statement, spec, name: 'default' });
        if (clause?.namedBindings) {
          if (ts.isNamespaceImport(clause.namedBindings)) data.imports.set(clause.namedBindings.name.text, { statement, spec, name: '*' });
          else for (const item of clause.namedBindings.elements) data.imports.set(item.name.text, { statement, spec, name: item.propertyName?.text ?? item.name.text });
        }
      } else if (ts.isExportDeclaration(statement)) {
        const spec = statement.moduleSpecifier?.text ?? null;
        if (!statement.exportClause) data.stars.push(spec);
        else if (ts.isNamedExports(statement.exportClause)) for (const item of statement.exportClause.elements) data.exports.set(item.name.text, { spec, name: item.propertyName?.text ?? item.name.text });
        else throw new Error(`Unsupported SDK namespace export in ${path}; use named exports`);
      } else if (ts.isVariableStatement(statement)) {
        for (const item of statement.declarationList.declarations) if (ts.isIdentifier(item.name)) define(item.name.text, statement);
      } else if (statement.name && ts.isIdentifier(statement.name)) define(statement.name.text, statement);
      else if (ts.isExportAssignment(statement) || statement.modifiers?.some(m => m.kind === ts.SyntaxKind.ExportKeyword)) {
        throw new Error(`Unsupported anonymous SDK export in ${path}; use named declarations`);
      }
    }
    return data;
  }
  function find(path, name, trail = new Set()) {
    const key = `${path}:${name}`;
    if (trail.has(key)) return false;
    trail.add(key);
    const data = module(path);
    if (data.definitions.has(name) || data.exports.has(name)) return true;
    return data.stars.some(spec => {
      const target = resolveImport(path, spec);
      return target && find(target, name, trail);
    });
  }
  function select(path, name) {
    const key = `${path}:${name}`;
    if (visiting.has(key)) return;
    visiting.add(key);
    const data = module(path);
    if (name === '*') {
      for (const [symbol, statements] of data.definitions) {
        if ([...statements].some(statement => statement.modifiers?.some(m => m.kind === ts.SyntaxKind.ExportKeyword))) select(path, symbol);
      }
      for (const symbol of data.exports.keys()) select(path, symbol);
      if (data.stars.length) throw new Error(`SDK entry ${path} must explicitly name its public exports`);
      return;
    }
    const forwarded = data.exports.get(name);
    let resolvedForward = false;
    if (forwarded) {
      data.forwarded.set(name, forwarded);
      if (forwarded.spec !== null) {
        const target = resolveImport(path, forwarded.spec);
        if (target) select(target, forwarded.name);
        resolvedForward = true;
      } else if (forwarded.name !== name) {
        select(path, forwarded.name);
        resolvedForward = true;
      }
      // `export { Local }` retains its export statement and follows the local
      // declaration/import below without recursively revisiting the same key.
    }
    if (data.imports.has(name)) {
      data.imported.add(name);
      const imported = data.imports.get(name);
      const target = resolveImport(path, imported.spec);
      if (target) select(target, imported.name);
      return;
    }
    if (resolvedForward && !data.definitions.has(name)) return;
    const definitions = data.definitions.get(name);
    if (!definitions) {
      const spec = data.stars.find(spec => { const target = resolveImport(path, spec); return target && find(target, name); });
      if (!spec) throw new Error(`Missing exported declaration ${path}:${name}`);
      data.forwarded.set(name, { spec, name });
      select(resolveImport(path, spec), name);
      return;
    }
    function visit(node) {
      if (ts.isImportTypeNode(node) && ts.isLiteralTypeNode(node.argument) && ts.isStringLiteral(node.argument.literal)) {
        const target = resolveImport(path, node.argument.literal.text);
        if (target) select(target, node.qualifier ? node.qualifier.getText(data.source).split('.')[0] : '*');
      }
      if (ts.isIdentifier(node) && (data.definitions.has(node.text) || data.imports.has(node.text))) select(path, node.text);
      ts.forEachChild(node, visit);
    }
    // Overloads and declaration merging share one symbol. Every declaration,
    // and every type referenced only by an earlier declaration, is public.
    for (const statement of definitions) {
      if (data.selected.has(statement)) continue;
      data.selected.add(statement);
      visit(statement);
    }
  }
  select(entry, '*');
  const result = {};
  for (const [path, data] of parsed) {
    const statements = [];
    for (const statement of data.source.statements) {
      if (ts.isImportDeclaration(statement) && statement.importClause) {
        const clause = statement.importClause;
        const name = clause.name && data.imported.has(clause.name.text) ? clause.name : undefined;
        let bindings = clause.namedBindings;
        if (bindings && ts.isNamedImports(bindings)) {
          const elements = bindings.elements.filter(item => data.imported.has(item.name.text));
          bindings = elements.length ? ts.factory.updateNamedImports(bindings, elements) : undefined;
        } else if (bindings && !data.imported.has(bindings.name.text)) bindings = undefined;
        if (name || bindings) statements.push(printer.printNode(ts.EmitHint.Unspecified,
          ts.factory.updateImportDeclaration(statement, statement.modifiers,
            ts.factory.updateImportClause(clause, clause.isTypeOnly, name, bindings), statement.moduleSpecifier, statement.attributes), data.source));
      } else if (data.selected.has(statement)) statements.push(printer.printNode(ts.EmitHint.Unspecified, statement, data.source));
    }
    for (const [name, target] of data.forwarded) statements.push(`export { ${target.name}${target.name === name ? '' : ` as ${name}`} }${target.spec === null ? '' : ` from ${JSON.stringify(target.spec)}`};`);
    if (statements.length) {
      const text = statements.join('\n');
      // Only generated artifact-binding literals are excluded. A genuine
      // public literal type, even one containing 64 hex digits, remains ABI.
      result[path] = (path === 'src-tauri/resources/format-plugins/formatPluginStartup.generated.d.ts'
        ? text.replace(/"[0-9a-f]{64}"/g, '"__BUILD_DIGEST__"') : text) + '\n';
    }
  }
  return result;
}

export function publicContractSnapshot(root = repositoryRoot) {
  const options = ts.parseJsonConfigFileContent(ts.readConfigFile(resolve(root, 'tsconfig.app.json'), ts.sys.readFile).config, ts.sys, root).options;
  const virtualOutput = resolve(root, '.scratch/sdk-declarations');
  const declarations = new Map();
  const program = ts.createProgram([resolve(root, 'src/formats/frontend/completePlugin.ts')], {
    ...options, incremental: false, tsBuildInfoFile: undefined, noEmit: false, declaration: true,
    emitDeclarationOnly: true, noEmitOnError: false, rootDir: root, outDir: virtualOutput,
  });
  const emitted = program.emit(undefined, (path, text) => {
    if (path.endsWith('.d.ts')) declarations.set(relative(virtualOutput, path).split('\\').join('/'), text);
  });
  const selected = declarationClosure(declarations, 'src/formats/frontend/completePlugin.d.ts');
  const relevantDiagnostics = [...program.getSyntacticDiagnostics(), ...program.getSemanticDiagnostics(), ...emitted.diagnostics].filter(d => d.category === ts.DiagnosticCategory.Error
    && (!d.file || Object.hasOwn(selected, relative(root, d.file.fileName).replace(/\.tsx?$/, '.d.ts').split('\\').join('/'))));
  if (relevantDiagnostics.length) throw new Error(ts.formatDiagnosticsWithColorAndContext(relevantDiagnostics, {
    getCanonicalFileName: name => name, getCurrentDirectory: () => root, getNewLine: () => '\n',
  }));
  const snapshot = canonical({ schemaVersion: 'prisena-parquet-frontend-contract-v2',
    semantics: JSON.parse(readFileSync(resolve(root, 'plugins/contracts/parquet-frontend-semantics-v2.json'), 'utf8')),
    declarations: selected });
  const text = `${JSON.stringify(snapshot, null, 2)}\n`;
  if (Buffer.byteLength(text) > 2 * 1024 * 1024) throw new Error('SDK declaration snapshot exceeds 2 MiB');
  return text;
}
export function updatePublicContract(mode, root = repositoryRoot) {
  const text = publicContractSnapshot(root);
  const path = resolve(root, snapshotPath);
  if (mode === 'write') writeFileSync(path, text);
  else if (!existsSync(path) || readFileSync(path, 'utf8') !== text) throw new Error('Public SDK declaration snapshot is stale; run format-plugins:write');
  return text;
}
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  checkWireContracts(repositoryRoot);
  updatePublicContract(process.argv[2] === 'write' ? 'write' : 'check');
}
