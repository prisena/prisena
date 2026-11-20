import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

import { parseManifest } from "../scripts/format-plugins";
import { createPlugin, parseScaffoldArguments, renderScaffold } from "../scripts/plugin-new";

test("scaffold options select the file extension, target shape and Query", () => {
  expect(parseScaffoldArguments(["test-format"])).toEqual({
    id: "test-format", shape: "file", extension: ".testformat", query: false,
  });
  expect(parseScaffoldArguments(["test-format", "--query", "--extension", "example"]))
    .toEqual({ id: "test-format", shape: "file", extension: ".example", query: true });
  expect(parseScaffoldArguments(["test-format", "--shape", "directory", "--query"]))
    .toEqual({ id: "test-format", shape: "directory", extension: null, query: true });
});

test("invalid ids and options fail before declaring a plugin", () => {
  for (const id of ["", "../outside", "Test", "a--b", "0file", "a".repeat(65)]) {
    expect(() => parseScaffoldArguments([id])).toThrow("Plugin id");
  }
  for (const flags of [
    ["--shape", "link"], ["--extension"], ["--extension", "../x"],
    ["--shape", "directory", "--extension", ".demo"], ["--query", "--query"], ["--unknown"],
  ]) {
    expect(() => parseScaffoldArguments(["demo", ...flags])).toThrow();
  }
});

test("rendered file and directory scaffolds use the declared source and real facts", () => {
  for (const shape of ["file", "directory"] as const) {
    for (const query of [false, true]) {
      const args = ["demo-format", "--shape", shape];
      if (query) args.push("--query");
      const scaffold = renderScaffold(parseScaffoldArguments(args), []);
      const source = scaffold.files.get(`${scaffold.plugin}/native/src/lib.rs`)!;
      const driver = scaffold.files.get(`${scaffold.plugin}/native/host_tests/mod.rs`)!;
      const manifest = parseManifest(JSON.parse(scaffold.files.get(`${scaffold.plugin}/plugin.json`)!));
      expect(manifest.formatId).toBe("demoformat");
      expect(manifest.targetShape).toBe(shape);
      expect(manifest.capabilities.includes("query")).toBe(query);
      expect(manifest.native.sessionStore).toBe(true);
      expect(source).toContain("LocalSource::observe(&file)");
      expect(source).toContain("encode_open_document(overview, document)");
      expect(source.trimEnd().split("\n").length).toBeLessThanOrEqual(200);
      expect(source.includes("RetainedTable::new")).toBe(query);
      expect(driver).toContain("fn driver() -> Option<Driver>");
      const column = shape === "file" ? "bytes" : "marker_bytes";
      expect(driver.includes(`WHERE ${column} = ${Buffer.byteLength(scaffold.sample)}`)).toBe(query);
      expect(driver.includes("with_revision_member")).toBe(query && shape === "directory");
      if (shape === "file") {
        expect(source).toContain("local_standalone_file");
        expect(scaffold.fixture).toBe("test-data/demo-format-scaffold.demoformat");
      } else {
        expect(source).toContain("open_local_table_member_checked");
        expect(source).toContain("Recognition marker");
        expect(source).toContain("overview.file_size = None");
        expect(manifest.recognition.directory?.markers).toEqual([{ path: "format.marker", kind: "file" }]);
      }
    }
  }
});

test("maximum-length ids yield bounded target kinds and adapters", () => {
  for (const shape of ["file", "directory"] as const) {
    const scaffold = renderScaffold(parseScaffoldArguments(["s".repeat(64), "--shape", shape, "--query"]), []);
    const spec = parseManifest(JSON.parse(scaffold.files.get(`${scaffold.plugin}/plugin.json`)!));
    const adapter = scaffold.files.get(`${scaffold.plugin}/native/src/lib.rs`)!;
    expect(spec.targetKind.length).toBe(64);
    expect(adapter.trimEnd().split("\n").length).toBeLessThanOrEqual(200);
  }
});

function scratch() {
  const root = mkdtempSync(join(tmpdir(), "prisena-plugin-new-"));
  const write = (path: string, bytes: string) => {
    const file = join(root, path);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, bytes);
  };
  return { root, write, close: () => rmSync(root, { force: true, recursive: true }) };
}

test("a duplicate id or occupied directory leaves the user's files intact", () => {
  const repo = scratch();
  try {
    const existing = renderScaffold(parseScaffoldArguments(["existing"]), []);
    repo.write(`${existing.plugin}/plugin.json`, existing.files.get(`${existing.plugin}/plugin.json`)!);
    repo.write("plugins/formats/occupied/notes.txt", "keep this");
    mkdirSync(join(repo.root, "test-data"));
    expect(() => createPlugin(repo.root, parseScaffoldArguments(["existing"])))
      .toThrow("Plugin directory already exists");
    expect(() => createPlugin(repo.root, parseScaffoldArguments(["occupied"])))
      .toThrow("Plugin directory already exists");
    expect(readFileSync(join(repo.root, "plugins/formats/occupied/notes.txt"), "utf8")).toBe("keep this");
    expect(readdirSync(join(repo.root, "plugins/formats")).sort()).toEqual(["existing", "occupied"]);
  } finally {
    repo.close();
  }
});

test("creation rejects unsafe programmatic options and a symlinked fixture root", () => {
  const repo = scratch();
  const outside = scratch();
  try {
    mkdirSync(join(repo.root, "plugins/formats"), { recursive: true });
    symlinkSync(outside.root, join(repo.root, "test-data"));
    const options = parseScaffoldArguments(["demo", "--shape", "directory"]);
    expect(() => createPlugin(repo.root, { ...options, extension: "/../../escape" }))
      .toThrow("Directory recognition");
    expect(() => createPlugin(repo.root, options)).toThrow("must be a real directory");
    expect(readdirSync(outside.root)).toEqual([]);
    expect(readdirSync(join(repo.root, "plugins/formats"))).toEqual([]);
  } finally {
    repo.close();
    outside.close();
  }
});

test("a registration error rolls back the new plugin and sample", () => {
  const repo = scratch();
  try {
    const existing = renderScaffold(parseScaffoldArguments(["existing"]), []);
    repo.write(`${existing.plugin}/plugin.json`, existing.files.get(`${existing.plugin}/plugin.json`)!);
    repo.write("Cargo.lock", "# existing lock\n");
    mkdirSync(join(repo.root, "test-data"));
    // The generator reads the root message catalog while validating all declarations.
    expect(() => createPlugin(repo.root, parseScaffoldArguments(["demo"]))).toThrow("src/i18n/en.ts");
    expect(readdirSync(join(repo.root, "plugins/formats"))).toEqual(["existing"]);
    expect(readdirSync(join(repo.root, "test-data"))).toEqual([]);
    expect(readFileSync(join(repo.root, "Cargo.lock"), "utf8")).toBe("# existing lock\n");
  } finally {
    repo.close();
  }
});
