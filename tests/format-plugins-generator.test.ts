import { describe, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import {
  OUTPUTS,
  PluginManifestError,
  loadManifests,
  magicHex,
  parseManifest,
  renderOutputs,
  staleOutputs,
  validateManifests,
} from "../scripts/format-plugins";

const repositoryRoot = resolve(import.meta.dir, "..");

function manifest(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    schemaVersion: "prisena-format-plugin-source-v3",
    id: "csv-probe",
    formatId: "csvprobe",
    targetKind: "csvProbeFile",
    targetShape: "file",
    capabilities: ["open"],
    functions: ["csvprobe.open", "csvprobe.recognize"],
    recognition: { extensions: [".csv"] },
    open: { label: "workspace.openFile", hint: "workspace.openFileHelp", icon: "dataFile", order: 200, picker: "file" },
    native: { adapter: { entry: "crates/prisena-default-worker/src/csv_probe_adapter.rs", factory: "CsvProbeAdapter" } },
    ...overrides,
  };
}

function rejection(value: unknown): string {
  try {
    parseManifest(value);
  } catch (error) {
    expect(error).toBeInstanceOf(PluginManifestError);
    return (error as Error).message;
  }
  throw new Error("the declaration was accepted");
}

/** A minimal repository holding only what validation reads. */
function fixture(manifests: readonly Record<string, unknown>[], features = ["plugin-csv-probe"]) {
  const root = mkdtempSync(join(tmpdir(), "prisena-format-plugins-"));
  const write = (path: string, content: string) => {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), content);
  };
  write("crates/prisena-default-worker/Cargo.toml",
    `[package]\nname = "w"\n\n[features]\ndefault = []\n${features.map((name) => `${name} = []`).join("\n")}\n\n[dependencies]\n`);
  write("crates/prisena-default-worker/src/csv_probe_adapter.rs", "pub(crate) struct CsvProbeAdapter;\n");
  write("src/i18n/en.ts", '"workspace.openFile": "Open",\n"workspace.openFileHelp": "Help",\n');
  write("src/generated/semanticMarks.ts", 'export const WORKBENCH_ICON_BINDINGS = {\n  "dataFile": {},\n};\n');
  for (const value of manifests) write(`plugins/formats/${String(value.id)}/plugin.json`, JSON.stringify(value));
  return { root, write, close: () => rmSync(root, { recursive: true, force: true }) };
}

describe("format-plugin generator", () => {
  test("the repository declarations validate and their outputs are current", () => {
    const manifests = loadManifests(repositoryRoot);
    expect(manifests.length).toBeGreaterThan(0);
    expect(staleOutputs(repositoryRoot, renderOutputs(repositoryRoot, manifests))).toEqual([]);
  });

  test("a declaration is closed and follows the capability Function rules", () => {
    expect(parseManifest(manifest()).functions).toEqual(["csvprobe.open", "csvprobe.recognize"]);
    expect(rejection(manifest({ frontendProfile: {} }))).toContain("unknown field frontendProfile");
    expect(rejection(manifest({ formatId: "csvProbe", functions: ["csvProbe.open", "csvProbe.recognize"] })))
      .toContain("lowercase alphanumeric");
    expect(rejection(manifest({ schemaVersion: "prisena-format-plugin-source-v2" }))).toContain("v3");
    expect(rejection(manifest({ capabilities: [] }))).toContain("must include open");
    expect(rejection(manifest({ functions: ["csvprobe.open"] }))).toContain("requires csvprobe.recognize");
    expect(rejection(manifest({ functions: ["csvprobe.open", "other.recognize"] }))).toContain("must be csvprobe.<kebab-name>");
    expect(rejection(manifest({ functions: ["csvprobe.recognize", "csvprobe.open"] }))).toContain("sorted");
    expect(rejection(manifest({ capabilities: ["open", "query"] }))).toContain("requires csvprobe.query");
    expect(rejection(manifest({ functions: ["csvprobe.open", "csvprobe.query", "csvprobe.recognize"] })))
      .toContain("requires capability query");
    expect(rejection(manifest({ functions: ["csvprobe.open", "csvprobe.recognize", "csvprobe.schema"] })))
      .toContain("requires capability metadataPreview");
    expect(rejection(manifest({ capabilities: ["open", "metadataPreview"] }))).toContain("no metadata Function");
    // A frontend module alone is admitted: block renderers and SQL defaults
    // need no Generator; Generator options exist exactly with Generate.
    expect(parseManifest(manifest({ frontend: { entry: "src/formats/frontend/csvprobe.ts", moduleExport: "csvProbe" } }))
      .frontend?.moduleExport).toBe("csvProbe");
    expect(rejection(manifest({ generator: { entry: "src/formats/generator/csvprobe.ts", moduleExport: "csvProbeGenerator" } })))
      .toContain("declares generate exactly when it names generator options");
    expect(rejection(manifest({ targetKind: "csv-probe-file" }))).toContain("targetKind");
    expect(rejection(manifest({ targetShape: "table" }))).toContain("targetShape");
    expect(rejection(manifest({ recognition: { extensions: ["csv"] } }))).toContain("recognition.extensions");
    // The Host refuses a plugin without an extension, so the generator does too.
    expect(rejection(manifest({ recognition: { extensions: [] } }))).toContain("at least one extension");
    expect(rejection(manifest({ recognition: { extensions: [".csv"], magic: { start: "0xZZ" } } }))).toContain("hex");
    expect(rejection(manifest({ native: { adapter: { entry: "src/x.rs", factory: "X" } } }))).toContain("native.adapter.entry");
    // What a local Open's metadata capture counts is optional, and closed.
    const progress = { label: "workspace.openFile", detail: "workspace.openFileHelp", icon: "dataFile" };
    expect(parseManifest(manifest()).open.progress).toBeNull();
    expect(parseManifest(manifest({ open: { ...manifest().open as object, progress } })).open.progress).toEqual(progress);
    expect(rejection(manifest({ open: { ...manifest().open as object, progress: { ...progress, unit: "x" } } })))
      .toContain("unknown field unit");
    expect(rejection(manifest({ open: { ...manifest().open as object, progress: { label: progress.label, icon: "dataFile" } } })))
      .toContain("open.progress");
  });

  test("magic is ASCII or 0x-prefixed lowercase hex", () => {
    expect(magicHex("PAR1")).toBe("50415231");
    expect(magicHex("0x0a0b")).toBe("0a0b");
  });

  test("an extensionless file is recognized by a declared magic alone", () => {
    const recognition = (magic: Record<string, unknown>) => manifest({ recognition: { extensions: [".csv"], magic } });
    expect(parseManifest(recognition({ start: "PAR1", extensionless: true })).recognition.magic)
      .toEqual({ start: "PAR1", end: null, extensionless: true });
    expect(parseManifest(manifest()).recognition.magic.extensionless).toBe(false);
    expect(rejection(recognition({ extensionless: true }))).toContain("needs a start or end magic");
    expect(rejection(recognition({ start: "PAR1", extensionless: "yes" }))).toContain("must be a boolean");
  });

  test("cross-declaration rules and named source facts are enforced", () => {
    const valid = fixture([manifest()]);
    try {
      validateManifests(valid.root, loadManifests(valid.root));
    } finally {
      valid.close();
    }
    const cases: [readonly Record<string, unknown>[], string, string[]?][] = [
      [[manifest(), manifest({ id: "csv-probe-two", open: { ...manifest().open as object, order: 200 } })],
        "repeats open.order", ["plugin-csv-probe", "plugin-csv-probe-two"]],
      [[manifest(), manifest({ id: "csv-probe-two", targetKind: "csvProbeTable", open: { ...manifest().open as object, order: 201 } })],
        "disagrees", ["plugin-csv-probe", "plugin-csv-probe-two"]],
      [[manifest(), manifest({ id: "other", formatId: "other", functions: ["other.open", "other.recognize"], open: { ...manifest().open as object, order: 201 } })],
        "reuses target kind", ["plugin-csv-probe", "plugin-other"]],
      [[manifest()], "declares no plugin-csv-probe feature", []],
      [[manifest({ open: { ...manifest().open as object, label: "app.unknownLabel" } })], "unknown message app.unknownLabel"],
      [[manifest({ open: { ...manifest().open as object, icon: "noSuchIcon" } })], "unknown icon noSuchIcon"],
      [[manifest({ open: { ...manifest().open as object,
        progress: { label: "workspace.openFile", detail: "app.noSuchDetail", icon: "dataFile" } } })],
        "unknown message app.noSuchDetail"],
      [[manifest({ open: { ...manifest().open as object,
        progress: { label: "workspace.openFile", detail: "workspace.openFileHelp", icon: "noSuchUnit" } } })],
        "unknown icon noSuchUnit"],
      [[manifest({ native: { adapter: { entry: "crates/prisena-default-worker/src/csv_probe_adapter.rs", factory: "Missing" } } })],
        "defines no struct Missing"],
    ];
    for (const [manifests, message, features] of cases) {
      const repository = fixture(manifests, features);
      try {
        expect(() => validateManifests(repository.root, loadManifests(repository.root))).toThrow(message);
      } finally {
        repository.close();
      }
    }
  });

  test("a plugin without a frontend is registered through the generic Inspection Document path", () => {
    const repository = fixture([manifest()]);
    try {
      const outputs = new Map(renderOutputs(repository.root).map((file) => [file.path, file.content]));
      expect(outputs.get(OUTPUTS.manifests)).toContain('"targetKind": "csvProbeFile"');
      expect(outputs.get(OUTPUTS.buildSelection)).toContain("__PRISENA_PLUGIN_SELECTED_CSV_PROBE__");
      const plugins = outputs.get(OUTPUTS.plugins) ?? "";
      expect(plugins).toContain('import { defineDocumentPlugin } from "./documentPlugin";');
      expect(plugins).toContain("...(PLUGIN_SELECTED_CSV_PROBE ? [defineDocumentPlugin(");
      expect(plugins).toContain("pluginDeclaration(PLUGIN_MANIFEST_CSV_PROBE, BUILD_QUERY, BUILD_GENERATE)");
      // No frontend module is imported for it, and nothing else names it.
      expect(plugins).not.toContain("definePlugin(");
      expect(plugins).not.toContain("csvProbe");
      expect(outputs.get(OUTPUTS.workerFactories)).toContain('#[cfg(feature = "plugin-csv-probe")]');
      expect(outputs.get(OUTPUTS.workerFactories)).toContain("implementation_0::CsvProbeAdapter::new(admission)");
    } finally {
      repository.close();
    }
  });

  test("a plugin declares Generate exactly when it names its Generator options", () => {
    const generate = {
      capabilities: ["open", "generate"],
      functions: ["csvprobe.generate", "csvprobe.open", "csvprobe.recognize"],
    };
    expect(rejection(manifest(generate))).toContain("declares generate exactly when it names generator options");
    // The options are the plugin's own; a frontend module is not required.
    const declared = parseManifest(manifest({
      ...generate,
      generator: { entry: "src/formats/generator/csvprobe.ts", moduleExport: "csvProbeGenerator" },
    }));
    expect(declared.frontend).toBeNull();
    expect(declared.generator?.moduleExport).toBe("csvProbeGenerator");
  });
});
