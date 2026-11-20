import { spawnSync } from "node:child_process";
import {
  closeSync, lstatSync, mkdirSync, openSync, readFileSync, realpathSync, rmSync, rmdirSync, writeFileSync,
} from "node:fs";
import { dirname, join, resolve } from "node:path";

import {
  EXTENSION, PLUGIN_ID, PLUGIN_SOURCE_SCHEMA, loadManifests, nativePackage,
  parseManifest, pascalCase, renderOutputs, rustfmt, writeOutputs,
} from "./format-plugins";
import type { PluginManifest } from "./format-plugins";

const usage = "Usage: bun run plugin:new <id> [--shape file|directory] [--extension <ext>] [--query]";
const templateDirectory = join(import.meta.dir, "templates/plugin");
export const scaffoldDirectoryMarker = "format.marker";

export function scaffoldFixturePath(id: string, extension: string | null): string {
  return `test-data/${id}-scaffold${extension ?? ""}`;
}

export interface ScaffoldOptions {
  id: string;
  shape: "file" | "directory";
  extension: string | null;
  query: boolean;
}

function checkId(id: string | undefined): asserts id is string {
  if (id === undefined || id.length > 64 || !PLUGIN_ID.test(id)) {
    throw new Error("Plugin id must be lowercase kebab-case with at most 64 characters.");
  }
}

function checkOptions(options: ScaffoldOptions): void {
  checkId(options.id);
  if (options.shape !== "file" && options.shape !== "directory") {
    throw new Error("Target shape must be file or directory.");
  }
  if (options.shape === "directory" && options.extension !== null) {
    throw new Error("Directory recognition uses format.marker. Use --extension with --shape file.");
  }
  if (options.shape === "file" && (typeof options.extension !== "string" || !EXTENSION.test(options.extension))) {
    throw new Error("File recognition requires a lowercase extension.");
  }
  if (typeof options.query !== "boolean") throw new Error("Query selection must be Boolean.");
}

export function parseScaffoldArguments(args: readonly string[]): ScaffoldOptions {
  const [id, ...flags] = args;
  checkId(id);
  let shape: ScaffoldOptions["shape"] = "file";
  let extension: string | null = null;
  let query = false;
  const seen = new Set<string>();
  for (let i = 0; i < flags.length; i++) {
    const flag = flags[i]!;
    if (seen.has(flag)) throw new Error(`Repeated option ${flag}.`);
    seen.add(flag);
    switch (flag) {
      case "--shape": {
        const value = flags[++i];
        if (value !== "file" && value !== "directory") {
          throw new Error("--shape requires file or directory.");
        }
        shape = value;
        break;
      }
      case "--extension": {
        const value = flags[++i];
        const dotted = value?.startsWith(".") ? value : `.${value ?? ""}`;
        if (!EXTENSION.test(dotted)) throw new Error("--extension requires a lowercase file extension.");
        extension = dotted;
        break;
      }
      case "--query":
        query = true;
        break;
      default:
        throw new Error(`Unknown option ${flag}.`);
    }
  }
  if (shape === "file" && extension === null) extension = `.${id.replaceAll("-", "").slice(0, 23)}`;
  const options = { id, shape, extension, query };
  checkOptions(options);
  return options;
}

function render(template: string, replacements: Readonly<Record<string, string>>): string {
  const source = readFileSync(join(templateDirectory, template), "utf8");
  return source.replaceAll(/\{\{([A-Z_]+)\}\}/gu, (_, key: string) => {
    const value = replacements[key];
    if (value === undefined) throw new Error(`Missing ${key} in the ${template} template.`);
    return value;
  });
}

export function renderScaffold(options: ScaffoldOptions, existing: readonly PluginManifest[]) {
  checkOptions(options);
  const { id, shape, extension, query } = options;
  if (existing.some((manifest) => manifest.id === id)) throw new Error(`Plugin ${id} already exists.`);
  const format = id.replaceAll("-", "");
  const peer = existing.find((manifest) => manifest.formatId === format);
  if (peer) throw new Error(`Format id ${format} already belongs to plugin ${peer.id}.`);
  const pascal = pascalCase(id);
  const directory = shape === "directory";
  const kind = directory ? "Directory" : "File";
  const icon = directory ? "folder" : "dataFile";
  const stem = pascal[0]!.toLowerCase() + pascal.slice(1);
  const target = stem.length + kind.length <= 64 ? stem + kind : stem;
  const targetOwner = existing.find((manifest) => manifest.targetKind === target);
  if (targetOwner) throw new Error(`Target kind ${target} already belongs to plugin ${targetOwner.id}.`);
  const usedOrders = new Set(existing.map((manifest) => manifest.open.order));
  let order = existing.reduce((highest, manifest) => Math.max(highest, manifest.open.order), 0) + 1;
  if (order > 65_535) {
    order = 0;
    while (usedOrders.has(order)) order++;
  }
  const label = `app.${format}ScaffoldLabel`;
  const hint = `app.${format}ScaffoldHint`;
  const manifest = {
    schemaVersion: PLUGIN_SOURCE_SCHEMA,
    id,
    formatId: format,
    targetKind: target,
    targetShape: shape,
    capabilities: query ? ["open", "query"] : ["open"],
    functions: {
      [`${format}.open`]: "open",
      ...(query ? { [`${format}.query`]: "engineExecution" } : {}),
      [`${format}.recognize`]: "control",
    },
    sources: [directory ? "localDirectory" : "localFile"],
    recognition: directory ? { directory: { markers: [{ path: scaffoldDirectoryMarker, kind: "file" }] } }
      : { extensions: [extension] },
    open: { label, hint, icon, order, picker: shape },
    messages: { entry: "i18n/en.ts", moduleExport: "messages" },
    native: { adapter: `${pascal}Adapter`, sessionStore: true },
  };
  parseManifest(manifest);

  const plugin = `plugins/formats/${id}`;
  const fixture = scaffoldFixturePath(id, extension);
  const fixtureName = fixture.slice("test-data/".length);
  const sample = `Sample source for ${id}.\n`;
  const column = directory ? "marker_bytes" : "bytes";
  const querySql = `SELECT COUNT(*) AS n FROM data WHERE ${column} = ${Buffer.byteLength(sample)}`;
  const open = `bun run plugin -- --plugins ${id} open ${fixture} --plugin ${id}`
    + (query ? ` --sql '${querySql}'` : "") + " --json";
  const values = {
    ID: id, FORMAT: format, ADAPTER: manifest.native.adapter, FUNCTIONS: `${pascal}Functions`,
    PACKAGE: nativePackage(id), KIND: kind, ICON: icon, MARKER: scaffoldDirectoryMarker,
    FIXTURE: fixture, FIXTURE_NAME: fixtureName, OPEN: open,
    COLUMN: column, FORM: directory ? "TableRoot" : "StandaloneFile",
    QUERY_SQL: querySql, REVISION_CASE: directory ? `.with_revision_member("${scaffoldDirectoryMarker}", |_, _| {})` : "",
  };
  const file = directory ? "directory" : "file";
  const native = render("native.rs.tmpl", {
    ...values,
    SOURCE_FORM: directory || query ? "AdapterLocalSourceForm," : "",
    ACCESS_FAILURE: directory ? "" : ", source_access_failure",
    QUERY_IMPORTS: query ? render("query-imports.rs.tmpl", values) : "",
    SESSION_TYPE: query ? "Session" : "()",
    SESSION: query ? render("session.rs.tmpl", values) : "",
    SOURCE: render(`${file}-source.rs.tmpl`, values),
    OVERVIEW: render(`${file}-overview.rs.tmpl`, values),
    QUERY_COLUMNS: query ? `vec!["${values.COLUMN}".into()]` : "Vec::new()",
    MUT: directory ? "mut " : "",
    PUBLISH: query ? render("publish-query.rs.tmpl", values) : "open.publish(&self.sessions, 0, (), bytes)",
    QUERY: query ? render("query.rs.tmpl", values) : "",
  });
  const hostTests = render("host-tests.rs.tmpl", {
    ...values,
    ROWS: query ? "1" : "0",
    QUERY_IMPORTS: query ? render("query-test-imports.rs.tmpl", values) : "",
    CASES: query ? render("query-case.rs.tmpl", values) : "Vec::new()",
  });
  const messages = { [label]: `${id} ${kind.toLowerCase()}`, [hint]: directory ? `Directory with ${scaffoldDirectoryMarker}` : extension };
  const files = new Map([
    [`${plugin}/plugin.json`, JSON.stringify(manifest, null, 2) + "\n"],
    [`${plugin}/i18n/en.ts`, `export const messages = ${JSON.stringify(messages, null, 2)} as const;\n`],
    [`${plugin}/native/Cargo.toml`, render("Cargo.toml.tmpl", { ...values, QUERY_DEPENDENCY: query ? "datafusion.workspace = true\n" : "" })],
    [`${plugin}/native/src/lib.rs`, rustfmt(native, "adapter")],
    [`${plugin}/native/host_tests/mod.rs`, rustfmt(hostTests, "Host tests")],
    [`${plugin}/README.md`, render("README.md.tmpl", {
      ...values,
      OBSERVATION: directory ? `The directory is recognized by the \`${scaffoldDirectoryMarker}\` member. Its Revision, size and modification time describe that member.`
        : "The Overview states the opened file's path, size, Revision and modification time.",
      QUERY_DESCRIPTION: query ? `The read-only Query exposes a single retained fact, \`${values.COLUMN}\`, in table \`data\`.\n\n` : "",
    })],
  ]);
  return { plugin, fixture, open, files, sample };
}

function requireDirectories(root: string, relative: string): void {
  let path = root;
  for (const part of relative.split("/")) {
    if (part === ".") continue;
    path = join(path, part);
    if (!lstatSync(path, { throwIfNoEntry: false })?.isDirectory()) {
      throw new Error(`${path} must be a real directory inside the repository.`);
    }
  }
}

function readOutput(path: string): string | null {
  const entry = lstatSync(path, { throwIfNoEntry: false });
  if (entry === undefined) return null;
  if (!entry.isFile()) throw new Error(`${path} must be a regular file.`);
  return readFileSync(path, "utf8");
}

function resolveLockfile(root: string): void {
  const cargo = spawnSync("cargo", ["metadata", "--format-version", "1"], {
    cwd: root, encoding: "utf8", stdio: ["ignore", "ignore", "pipe"],
  });
  if (cargo.error || cargo.status !== 0) {
    throw new Error(`Cargo could not resolve the workspace: ${cargo.error?.message ?? cargo.stderr.trim()}`);
  }
}

export function createPlugin(repository: string, options: ScaffoldOptions) {
  checkOptions(options);
  const root = realpathSync(repository);
  requireDirectories(root, "plugins/formats");
  requireDirectories(root, "test-data");
  const parent = join(root, "plugins/formats");
  const lock = join(parent, ".plugin-new.lock");
  const destination = join(parent, options.id);
  if (lstatSync(destination, { throwIfNoEntry: false })) {
    throw new Error(`Plugin directory already exists at ${destination}.`);
  }
  mkdirSync(lock);
  const created: string[] = [];
  const snapshots: { path: string; before: string | null; after: string }[] = [];
  const lockfile = join(root, "Cargo.lock");
  try {
    const scaffold = renderScaffold(options, loadManifests(root));
    if (readOutput(lockfile) === null) throw new Error("Cargo.lock is required to update the workspace.");
    const fixture = join(root, scaffold.fixture);
    if (lstatSync(fixture, { throwIfNoEntry: false })) {
      throw new Error(`Sample fixture already exists at ${fixture}.`);
    }
    mkdirSync(destination);
    created.push(destination);
    for (const [path, contents] of scaffold.files) {
      const absolute = join(root, path);
      mkdirSync(dirname(absolute), { recursive: true });
      writeFileSync(absolute, contents, { flag: "wx" });
    }
    if (options.shape === "directory") {
      mkdirSync(fixture);
      created.push(fixture);
      writeFileSync(join(fixture, scaffoldDirectoryMarker), scaffold.sample, { flag: "wx" });
    } else {
      const sample = openSync(fixture, "wx");
      created.push(fixture);
      try {
        writeFileSync(sample, scaffold.sample);
      } finally {
        closeSync(sample);
      }
    }
    const outputs = renderOutputs(root);
    for (const output of outputs) {
      requireDirectories(root, dirname(output.path));
      const path = join(root, output.path);
      const before = readOutput(path);
      if (before !== output.content) snapshots.push({ path, before, after: output.content });
    }
    writeOutputs(root, outputs);
    resolveLockfile(root);
    return scaffold;
  } catch (error) {
    const errors: unknown[] = [error];
    const recover = (action: () => void) => {
      try {
        action();
      } catch (failure) {
        errors.push(failure);
      }
    };
    for (const { path, before, after } of snapshots.reverse()) {
      recover(() => {
        if (!lstatSync(path, { throwIfNoEntry: false })?.isFile()
          || readFileSync(path, "utf8") !== after) return;
        if (before === null) rmSync(path);
        else writeFileSync(path, before);
      });
    }
    for (const path of created.reverse()) {
      recover(() => rmSync(path, { recursive: true, force: true }));
    }
    // Cargo owns lockfile updates and its own locking, including recovery.
    recover(() => {
      if (readOutput(lockfile)?.includes(`name = "${nativePackage(options.id)}"`)) {
        resolveLockfile(root);
      }
    });
    if (errors.length > 1) {
      throw new AggregateError(errors, errors.map(String).join("\n"));
    }
    throw error;
  } finally {
    rmdirSync(lock);
  }
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  if (args.length === 1 && args[0] === "--help") {
    console.log(usage);
  } else {
    try {
      const options = parseScaffoldArguments(args);
      const result = createPlugin(resolve(import.meta.dir, ".."), options);
      console.log(`Created ${result.plugin} with sample ${result.fixture}.`);
      console.log(result.open);
      console.log(`bun run default-worker:check --plugin ${options.id}`);
      console.log("bun run format-plugins:check");
    } catch (error) {
      console.error(`plugin:new: ${error instanceof Error ? error.message : String(error)}\n${usage}`);
      process.exitCode = 1;
    }
  }
}
