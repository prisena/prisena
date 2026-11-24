import { describe, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import {
  LEVEL_SLOTS,
  OUTPUTS,
  PluginManifestError,
  declarationOutput,
  loadManifests,
  magicHex,
  parseManifest,
  renderOutputs,
  staleOutputs,
  validateManifests,
  writeOutputs,
} from "../scripts/format-plugins";

const repositoryRoot = resolve(import.meta.dir, "..");

const OPEN_FUNCTIONS = { "csvprobe.open": "open", "csvprobe.recognize": "control" } as const;

function manifest(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    schemaVersion: "prisena-format-plugin-source-v13",
    id: "csv-probe",
    formatId: "csvprobe",
    targetKind: "csvProbeFile",
    targetShape: "file",
    capabilities: ["open"],
    functions: OPEN_FUNCTIONS,
    sources: ["localFile"],
    recognition: { extensions: [".csv"] },
    open: { label: "workspace.openFile", hint: "workspace.openFileHelp", icon: "dataFile", order: 200, picker: "file" },
    native: { adapter: "CsvProbeAdapter" },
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

test("frontend local picker eligibility comes from generated declaration sources", () => {
  const repository = fixture([manifest({ sources: ["localDirectory"] })]);
  try {
    const generated = renderOutputs(repository.root).find((file) => file.path === OUTPUTS.manifests)!.content;
    expect(generated).toMatch(/"sources": \[\s*"localDirectory"\s*\]/);
    expect(generated).not.toContain('"localFile"');
  } finally { repository.close(); }
});

test("remote range and captured copy are opt-in file authorities", () => {
  expect(rejection(manifest({ sources: ["localFile", "remote"] }))).toContain("sources[1]");
  expect(rejection(manifest({ targetShape: "directory", sources: ["localDirectory", "capturedCopy"] })))
    .toContain("capturedCopy requires a file target");
  expect(rejection(manifest({ targetShape: "directory", sources: ["localDirectory", "remoteRange"] })))
    .toContain("remoteRange requires a file target");
  expect(rejection(manifest({ sources: ["localFile", "remoteRange", "localDirectory"] })))
    .toContain("distinct and in the order");

  const value = manifest({ sources: ["localFile", "remoteRange", "capturedCopy"] });
  expect(parseManifest(value).sources).toEqual(["localFile", "remoteRange", "capturedCopy"]);
  const repository = fixture([value]);
  try {
    expect(() => renderOutputs(repository.root)).toThrow("must define remote-sources");
    repository.write("plugins/formats/csv-probe/native/Cargo.toml",
      '[package]\nname = "prisena-plugin-csv-probe"\n\n[features]\nremote-sources = []\n');
    const generated = renderOutputs(repository.root);
    expect(generated.find(({ path }) => path.endsWith("declaration.generated.rs"))?.content)
      .toMatch(/#\[cfg\(feature = "remote-sources"\)\]\s+OperationAuthorityKindV1::RemoteRangeRead/);
    expect(generated.find(({ path }) => path.endsWith("declaration.generated.rs"))?.content)
      .toMatch(/#\[cfg\(feature = "remote-sources"\)\]\s+OperationAuthorityKindV1::CapturedCopyRead/);
    expect(generated.find(({ path }) => path === OUTPUTS.workerCargo)?.content)
      .toContain('remote-sources = ["prisena-plugin-csv-probe?/remote-sources"]');
  } finally { repository.close(); }
});

test("native private payload revision is a positive u32 and reaches the Worker factory", () => {
  expect(parseManifest(manifest()).native.privatePayloadRevision).toBe(1);
  const adapter = "CsvProbeAdapter";
  const repository = fixture([manifest({ native: { adapter, privatePayloadRevision: 2 } })]);
  try {
    const generated = renderOutputs(repository.root).find((file) => file.path === OUTPUTS.workerFactories)!.content;
    expect(generated).toContain("private_payload_revision: 2");
    expect(generated).toContain('env!("PRISENA_PRIVATE_PAYLOAD_SOURCES_csv-probe")');
  } finally {
    repository.close();
  }
  for (const privatePayloadRevision of [0, -1, 1.5, 0x100000000, "2", null]) {
    expect(rejection(manifest({ native: { adapter, privatePayloadRevision } }))).toContain("privatePayloadRevision");
  }
});

test("native SessionStore forwarding is opt-in and uses both release methods", () => {
  const adapter = "CsvProbeAdapter";
  expect(parseManifest(manifest()).native.sessionStore).toBe(false);
  expect(rejection(manifest({ native: { adapter, sessionStore: "true" } })))
    .toContain("native.sessionStore must be a boolean");
  for (const enabled of [true, false]) {
    const repository = fixture([manifest({ native: { adapter, sessionStore: enabled } })]);
    try {
      const generated = renderOutputs(repository.root)
        .find(({ path }) => path === declarationOutput("csv-probe"))!.content;
      expect(generated.includes("macro_rules! impl_session_store")).toBe(enabled);
      expect(/SessionStore::release_session\(\s*&self\.sessions,\s*session_id,?\s*\)/u.test(generated))
        .toBe(enabled);
      expect(/SessionStore::release_owner\(\s*&self\.sessions,\s*owner,?\s*\)/u.test(generated))
        .toBe(enabled);
    } finally {
      repository.close();
    }
  }
});

test("native file read lease is bounded, literal and generated only into native declarations", () => {
  const native = { adapter: "CsvProbeAdapter", fileReadLease: { mode: "sharedOfdWholeFile", maximumSourceBytes: 1024, absentSuffixes: [".wal", ".wal.checkpoint", ".wal.recovery"] } };
  const parsed = parseManifest(manifest({ native }));
  expect(parsed.native.fileReadLease?.maximumSourceBytes).toBe(1024);
  for (const maximumSourceBytes of [0, Number.MAX_SAFE_INTEGER]) {
    expect(parseManifest(manifest({ native: { ...native, fileReadLease: { ...native.fileReadLease, maximumSourceBytes, absentSuffixes: ["a", "b", "c", "β".repeat(16)] } } })).native.fileReadLease?.maximumSourceBytes).toBe(maximumSourceBytes);
  }
  const literal = fixture([manifest({ native: { ...native, fileReadLease: { ...native.fileReadLease, absentSuffixes: ["\u0001.wal", "\"quoted"] } } })]);
  try {
    const generated = renderOutputs(literal.root).find((file) => file.path === declarationOutput("csv-probe"))!.content;
    expect(generated).toContain('"\\u{1}.wal"');
    expect(generated).toContain('"\\\"quoted"');
  } finally { literal.close(); }
  for (const [value, expected] of [[manifest({ native }), "Some(DeclaredFileReadLease"], [manifest(), "local_file_read_lease: None"]] as const) {
    const repository = fixture([value]);
    try {
      const generated = renderOutputs(repository.root).find((file) => file.path === declarationOutput("csv-probe"))!.content;
      expect(generated).toContain(expected);
    } finally {
      repository.close();
    }
  }
  for (const fileReadLease of [
    { ...native.fileReadLease, mode: "flock" },
    { ...native.fileReadLease, maximumSourceBytes: -1 },
    { ...native.fileReadLease, maximumSourceBytes: Number.MAX_SAFE_INTEGER + 1 },
    ...[[""], ["a/"], ["a\\"], ["a\0"], ["\ud800"], ["β".repeat(17)], ["x".repeat(33)], ["a", "a"], ["b", "a"], ["a", "b", "c", "d", "e"]].map((absentSuffixes) => ({ ...native.fileReadLease, absentSuffixes })),
  ]) {
    expect(rejection(manifest({ native: { adapter: native.adapter, fileReadLease } }))).toContain("fileReadLease");
  }
  expect(rejection(manifest({ native, sources: ["localFile", "localDirectory"] }))).toContain("standalone local-file");
  expect(rejection(manifest({ native, sources: ["localFile", "remoteRange"] }))).toContain("standalone local-file");
});

/**
 * A minimal repository with plugin sources and empty Cargo registration blocks.
 */
function fixture(manifests: readonly Record<string, unknown>[]) {
  const root = mkdtempSync(join(tmpdir(), "prisena-format-plugins-"));
  const write = (path: string, content: string) => {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), content);
  };
  write(OUTPUTS.workspaceCargo, `[workspace]
members = [
    "plugins/formats/*/native",
    # BEGIN GENERATED PLUGIN LEAF MEMBERS
    # END GENERATED PLUGIN LEAF MEMBERS
]
`);
  write(OUTPUTS.workerCargo, `[package]
name = "w"

[features]
default = []
manual = []
# BEGIN GENERATED PLUGIN FEATURES
# END GENERATED PLUGIN FEATURES

[dependencies]
# BEGIN GENERATED PLUGIN DEPENDENCIES
# END GENERATED PLUGIN DEPENDENCIES
`);
  write("src/i18n/en.ts", '"workspace.openFile": "Open",\n"workspace.openFileHelp": "Help",\n');
  write("src/generated/semanticMarks.ts", 'export const WORKBENCH_ICON_BINDINGS = {\n  "dataFile": {},\n};\n');
  for (const value of manifests) {
    const id = String(value.id);
    write(`plugins/formats/${id}/plugin.json`, JSON.stringify(value));
    write(`plugins/formats/${id}/native/Cargo.toml`, `[package]\nname = "prisena-plugin-${id}"\n`);
    write(`plugins/formats/${id}/native/src/lib.rs`,
      '#[path = "declaration.generated.rs"]\nmod declaration;\n\npub(crate) struct CsvProbeAdapter;\n');
  }
  return { root, write, close: () => rmSync(root, { recursive: true, force: true }) };
}

test("catalog derives Functions, guides and named build selections", () => {
  const repository = fixture([manifest()]);
  const config = "build-configs/csv-probe-development.json";
  try {
    repository.write(config, JSON.stringify({
      schemaVersion: "prisena-build-selection-v2",
      plugins: ["csv-probe"],
      formats: [],
      query: false,
      generate: [],
    }));
    repository.write(OUTPUTS.allFormatsDevelopment, "stale generated selection\n");
    repository.write("build-configs/private.json", "not a shared selection\n");
    repository.write("plugins/formats/csv-probe/README.md", "# CSV probe\n");
    for (const args of [["init", "--quiet"], ["add", "--", config]]) {
      const result = spawnSync("git", args, { cwd: repository.root, encoding: "utf8" });
      expect(result.status, result.stderr).toBe(0);
    }

    const catalog = renderOutputs(repository.root).find(({ path }) => path === OUTPUTS.catalog)!;
    expect(catalog.content).toContain("## csv-probe\n");
    expect(catalog.content).toContain("[Plugin guide](../plugins/formats/csv-probe/README.md)");
    expect(catalog.content).toContain("- Target `file` (`csvProbeFile`)\n- Capabilities `open`");
    expect(catalog.content).toContain(`](../${config})`);
    expect(catalog.content).toContain(`](../${OUTPUTS.allFormatsDevelopment})`);
    expect(catalog.content).not.toContain("private.json");
    expect(catalog.content).toContain("| `csvprobe.recognize` | `control` |");

    repository.write(OUTPUTS.catalog, catalog.content);
    rmSync(join(repository.root, config));
    const updated = renderOutputs(repository.root).find(({ path }) => path === OUTPUTS.catalog)!;
    expect(updated.content).not.toContain(config);
    expect(staleOutputs(repository.root, [updated])).toEqual([OUTPUTS.catalog]);
  } finally {
    repository.close();
  }
});

test("generates stable Cargo registration and admits the first plugin-owned leaf", () => {
  const generator = manifest({
    id: "csv-probe-two",
    capabilities: ["open", "generate"],
    functions: { "csvprobe.generate": "generation", ...OPEN_FUNCTIONS },
    generator: { entry: "generator/options.ts", moduleExport: "options" },
    open: { ...manifest().open as object, order: 201 },
  });
  const repository = fixture([manifest(), generator]);
  try {
    const generatorDirectory = "plugins/formats/csv-probe-two";
    const native = `${generatorDirectory}/native/Cargo.toml`;
    const packageTable = '[package]\nname = "prisena-plugin-csv-probe-two"\n';
    repository.write(`${generatorDirectory}/generator/options.ts`, "export const options = {};\n");
    expect(() => renderOutputs(repository.root)).toThrow("must define the generate feature");
    repository.write(native, `${packageTable}\n[features]\ngenerate = []\ntest-support = 1\n`);
    expect(() => renderOutputs(repository.root)).toThrow("feature test-support must be an array of strings");
    repository.write(native, `${packageTable}\n[features]\ngenerate = []\ntest-support = []\n`);

    const manifests = loadManifests(repository.root);
    const cargoOutputs = (plugins = manifests) => renderOutputs(repository.root, plugins)
      .filter(({ path }) => path === OUTPUTS.workspaceCargo || path === OUTPUTS.workerCargo);
    const [workspace, worker] = cargoOutputs();
    expect(workspace?.content).not.toContain('"plugins/formats/*/leaf"');
    expect(worker?.content).toContain('generate = ["prisena-plugin-csv-probe-two?/generate"]');
    expect(worker?.content).toContain('test-support = ["prisena-plugin-csv-probe-two?/test-support"]');
    expect(worker?.content).toContain('plugin-csv-probe = ["dep:prisena-plugin-csv-probe"]');
    expect(worker?.content).toContain('prisena-plugin-csv-probe-two = { path = "../../plugins/formats/csv-probe-two/native", optional = true }');
    expect(worker?.content).toContain("manual = []");
    expect(cargoOutputs([...manifests].reverse())).toEqual(cargoOutputs());
    const hostTests = renderOutputs(repository.root).find(({ path }) => path === OUTPUTS.workerHostTests);
    expect(hostTests?.content).toContain('any(feature = "plugin-csv-probe-two")');
    expect(hostTests?.content).toContain("The selected Worker Host tests require `--features test-support`.");

    expect(staleOutputs(repository.root, cargoOutputs())).toEqual([OUTPUTS.workerCargo]);
    expect(writeOutputs(repository.root, cargoOutputs())).toEqual([OUTPUTS.workerCargo]);
    expect(writeOutputs(repository.root, cargoOutputs())).toEqual([]);
    repository.write(OUTPUTS.workerCargo, worker!.content.replace('plugin-csv-probe = ["dep:prisena-plugin-csv-probe"]', "plugin-csv-probe = []"));
    expect(staleOutputs(repository.root, cargoOutputs())).toEqual([OUTPUTS.workerCargo]);
    expect(writeOutputs(repository.root, cargoOutputs())).toEqual([OUTPUTS.workerCargo]);

    const leaf = `${generatorDirectory}/leaf`;
    symlinkSync("missing-leaf", join(repository.root, leaf));
    expect(() => cargoOutputs()).toThrow(`leaf crate ${leaf}/Cargo.toml does not exist`);
    rmSync(join(repository.root, leaf));
    repository.write(`${leaf}/Cargo.toml`, "[workspace]\n");
    expect(() => cargoOutputs()).toThrow(`${leaf}/Cargo.toml package must be an object`);
    repository.write(`${leaf}/Cargo.toml`, '[package]\nname = "prisena-csvprobe"\n');
    expect(cargoOutputs()[0]?.content).toContain('"plugins/formats/*/leaf",');
    expect(writeOutputs(repository.root, cargoOutputs())).toEqual([OUTPUTS.workspaceCargo]);
    expect(writeOutputs(repository.root, cargoOutputs())).toEqual([]);
  } finally {
    repository.close();
  }
});

test("checks Cargo marker placement and preserves hand-written edits on a stale render", () => {
  const repository = fixture([manifest()]);
  const workerPath = join(repository.root, OUTPUTS.workerCargo);
  const workspacePath = join(repository.root, OUTPUTS.workspaceCargo);
  try {
    const worker = readFileSync(workerPath, "utf8");
    const workspace = readFileSync(workspacePath, "utf8");
    const placedEnd = "# END GENERATED PLUGIN FEATURES";
    const misplacedEnd = worker.replace("manual = []\n", "").replace(placedEnd, `manual = []\n${placedEnd}`);
    repository.write(OUTPUTS.workerCargo, misplacedEnd);
    expect(() => writeOutputs(repository.root, renderOutputs(repository.root)))
      .toThrow("PLUGIN FEATURES contains a hand-written entry or table");
    expect(readFileSync(workerPath, "utf8")).toBe(misplacedEnd);
    repository.write(OUTPUTS.workerCargo, worker);

    const misplacedLeaf = workspace.replace('    "plugins/formats/*/native",\n', '    "plugins/formats/*/native",\n]\ndefault-members = [\n');
    repository.write(OUTPUTS.workspaceCargo, misplacedLeaf);
    expect(() => renderOutputs(repository.root)).toThrow("Cargo leaf markers must be inside workspace.members");
    repository.write(OUTPUTS.workspaceCargo, workspace);

    const output = renderOutputs(repository.root).filter(({ path }) => path === OUTPUTS.workerCargo);
    for (const block of ["PLUGIN FEATURES", "PLUGIN DEPENDENCIES"]) {
      const begin = `# BEGIN GENERATED ${block}`;
      const end = `# END GENERATED ${block}`;
      const moved = output[0]!.content.replace(begin, "").replace(end, "")
        + `\n[package.metadata.registration]\n${begin}\n${end}\n`;
      repository.write(OUTPUTS.workerCargo, moved);
      expect(() => renderOutputs(repository.root)).toThrow("Worker Cargo markers must be inside their features and dependencies tables");
    }
    const edited = worker.replace("manual = []", 'manual = ["default"]');
    repository.write(OUTPUTS.workerCargo, edited);
    expect(() => writeOutputs(repository.root, output)).toThrow("changed while generating plugin registration");
    expect(readFileSync(workerPath, "utf8")).toBe(edited);
  } finally {
    repository.close();
  }
});

test("discovers plugin-owned Host tests in a separate feature-gated output", () => {
  const repository = fixture([manifest()]);
  const entry = "plugins/formats/csv-probe/native/host_tests/mod.rs";
  try {
    const before = new Map(renderOutputs(repository.root).map((file) => [file.path, file.content]));
    const previous = before.get(OUTPUTS.workerHostTests)!;
    expect(previous).not.toContain("csv-probe");

    repository.write("plugins/formats/csv-probe/native/host_tests/spawned.rs", "// Separate crate test.\n");
    expect(renderOutputs(repository.root).find((file) => file.path === OUTPUTS.workerHostTests)?.content).toBe(previous);

    repository.write(entry, "// Plugin-owned Worker test entry.\n");
    const after = renderOutputs(repository.root);
    expect(after.filter((file) => file.content !== before.get(file.path)).map((file) => file.path))
      .toEqual([OUTPUTS.workerHostTests]);
    const registration = after.find((file) => file.path === OUTPUTS.workerHostTests)!;
    expect(registration.content).toContain('#[cfg(feature = "plugin-csv-probe")]\n#[path = "../../../' + entry + '"]\npub(crate) mod plugin_csv_probe;');
    expect(registration.content).toContain('#[cfg(feature = "plugin-csv-probe")]\n        "csv-probe" => plugin_csv_probe::driver()');
    expect(registration.content).not.toContain("plugin_csv_probe::recorder()");
    repository.write(OUTPUTS.workerHostTests, previous);
    expect(staleOutputs(repository.root, [registration])).toEqual([OUTPUTS.workerHostTests]);

    repository.write(entry, "#[test]\nfn another_case() {}\n");
    expect(renderOutputs(repository.root).find((file) => file.path === OUTPUTS.workerHostTests)?.content)
      .toBe(registration.content);
    repository.write("plugins/formats/csv-probe/native/host_tests/recording.rs", "// Custom recorder.\n");
    const withRecorder = renderOutputs(repository.root);
    expect(withRecorder.find((file) => file.path === OUTPUTS.workerHostTests)?.content)
      .toMatch(/#\[cfg\(feature = "plugin-csv-probe"\)\]\s*"csv-probe" =>\s*(?:\{\s*)?plugin_csv_probe::recorder\(\)/);
    expect(withRecorder.filter((file) => file.content !== after.find((old) => old.path === file.path)?.content)
      .map((file) => file.path)).toEqual([OUTPUTS.workerHostTests]);
  } finally {
    repository.close();
  }
});

test("the generated Host test registry permits target-gated drivers and recorders to decline registration", () => {
  const repository = fixture([manifest()]);
  const entry = "plugins/formats/csv-probe/native/host_tests/mod.rs";
  const source = "crates/prisena-default-worker/src/test_registry.rs";
  try {
    repository.write("plugins/formats/csv-probe/native/host_tests/recording.rs", "pub(super) fn record() {}\n");
    repository.write(entry, `
use crate::host_query_tests::plugin_test_support::{Driver, RecordingEntry};

#[cfg(supported_test_target)]
mod recording;

#[cfg(supported_test_target)]
pub(crate) mod fixtures {
    pub(crate) const SENTINEL: u8 = 17;
}

pub(crate) fn driver() -> Option<Driver> {
    #[cfg(supported_test_target)]
    { Some(Driver(fixtures::SENTINEL)) }
    #[cfg(not(supported_test_target))]
    { None }
}

pub(crate) fn recorder() -> Option<RecordingEntry> {
    #[cfg(supported_test_target)]
    { Some(RecordingEntry { run: recording::record, exclusive: false }) }
    #[cfg(not(supported_test_target))]
    { None }
}
`);
    const registration = renderOutputs(repository.root).find((file) => file.path === OUTPUTS.workerHostTests)!;
    repository.write(registration.path, registration.content);
    repository.write(source, `
mod host_query_tests {
    pub(crate) mod plugin_test_support {
        #[derive(Debug, PartialEq)]
        pub(crate) struct Driver(pub(crate) u8);
        pub(crate) struct RecordingEntry {
            pub(crate) run: fn(),
            pub(crate) exclusive: bool,
        }
        pub(crate) enum RecordingPlan {
            Driver,
            Custom(RecordingEntry),
            Skip,
        }
    }
}
#[path = "host_tests.generated.rs"]
mod plugin_host_tests;

fn main() {
    use host_query_tests::plugin_test_support::{Driver, RecordingPlan};
    #[cfg(supported_test_target)]
    assert_eq!(plugin_host_tests::plugin_csv_probe::fixtures::SENTINEL, 17);
    assert_eq!(
        plugin_host_tests::driver("csv-probe"),
        cfg!(supported_test_target).then_some(Driver(17)),
    );
    match plugin_host_tests::recorder("csv-probe") {
        RecordingPlan::Custom(entry) => {
            assert!(cfg!(supported_test_target));
            assert!(!entry.exclusive);
            (entry.run)();
        }
        RecordingPlan::Skip => assert!(!cfg!(supported_test_target)),
        RecordingPlan::Driver => panic!("a custom recorder was registered"),
    }
    assert!(matches!(plugin_host_tests::recorder("driver-only"), RecordingPlan::Driver));
}
`);
    const binary = join(repository.root, "test_registry.exe");
    for (const targetFlags of [[], ["--cfg", "supported_test_target"]]) {
      const compiled = Bun.spawnSync([
        "rustc", "--edition", "2024", "--cfg", 'feature="plugin-csv-probe"', ...targetFlags,
        join(repository.root, source), "-o", binary,
      ]);
      if (compiled.exitCode !== 0) throw new Error(compiled.stderr.toString());
      expect(Bun.spawnSync([binary]).exitCode).toBe(0);
    }
  } finally {
    repository.close();
  }
});

describe("format-plugin generator", () => {
  test("the layout-owned information schema option is not a plugin switch", () => {
    expect(rejection(manifest({
      capabilities: ["open", "query"],
      functions: {
        "csvprobe.open": "open",
        "csvprobe.query": "engineExecution",
        "csvprobe.recognize": "control",
      },
      querySettings: [{
        key: "exposeInformationSchema", kind: "boolean", displayName: "Override layout",
        default: true, label: "workspace.openFile", description: "workspace.openFileHelp",
        engineKeys: ["datafusion.catalog.information_schema"],
      }],
    }))).toContain("owned by the Query table layout");
  });

  test("schema-qualified Query layout is closed and changes only its binding seam", () => {
    expect(parseManifest(manifest()).queryTableLayout).toBe("dataWithMetadata");
    expect(rejection(manifest({ queryTableLayout: "schemaQualified" })))
      .toContain("requires capability query");
    expect(rejection(manifest({ queryTableLayout: "arbitrary" })))
      .toContain("queryTableLayout");
    const repository = fixture([manifest({
      capabilities: ["open", "query"],
      functions: {
        "csvprobe.open": "open",
        "csvprobe.query": "engineExecution",
        "csvprobe.recognize": "control",
      },
      queryTableLayout: "schemaQualified",
    })]);
    try {
      const declaration = renderOutputs(repository.root)
        .find((file) => file.path === declarationOutput("csv-probe"))!.content;
      expect(declaration).toContain("query_table_layout: QueryTableLayoutV1::SchemaQualified");
      expect(declaration).toContain("fn query_binding(");
      expect(declaration).toContain("Result<QueryBinding, AdapterFailure>");
      expect(declaration).not.toContain("fn table_provider(");
    } finally {
      repository.close();
    }
  });

  test("the repository declarations validate and their outputs are current", () => {
    const manifests = loadManifests(repositoryRoot);
    expect(manifests.length).toBeGreaterThan(0);
    expect(staleOutputs(repositoryRoot, renderOutputs(repositoryRoot, manifests))).toEqual([]);
  });

  test("the optional SDK table hook does not declare Query and preserves the single Engine route", () => {
    const metadata = fixture([manifest()]);
    const query = fixture([manifest({
      capabilities: ["open", "query"],
      functions: { "csvprobe.open": "open", "csvprobe.query": "engineExecution", "csvprobe.recognize": "control" },
    })]);
    try {
      const metadataSource = renderOutputs(metadata.root).find((file) => file.path.endsWith("declaration.generated.rs"))!.content;
      expect(metadataSource).toContain("let _ = (session_id, request);");
      expect(metadataSource).toContain('Err(AdapterFailure::new("unsupported", "query"))');
      expect(metadataSource).toContain("self.0.table_provider(session_id, request)");
      expect(metadataSource).not.toContain('id: "csvprobe.query"');
      expect(parseManifest(manifest()).capabilities).toEqual(["open"]);
      const querySource = renderOutputs(query.root).find((file) => file.path.endsWith("declaration.generated.rs"))!.content;
      expect(querySource.match(/self\.0\.query\(session_id, request\)/g)).toHaveLength(1);
      expect(querySource).not.toContain("self.0.table_provider(session_id, request)");
      expect(querySource).not.toContain("let _ = (session_id, request);");
      expect(rejection(manifest({
        capabilities: ["open", "metadataPreview"],
        functions: { ...OPEN_FUNCTIONS, "csvprobe.table-provider": "retainedProjection" },
      }))).toContain("cannot name a Rust method");
    } finally { metadata.close(); query.close(); }
  });

  test("a declaration is closed and follows the capability Function rules", () => {
    expect(parseManifest(manifest()).functions).toEqual(["csvprobe.open", "csvprobe.recognize"]);
    expect(rejection(manifest({ frontendProfile: {} }))).toContain("unknown field frontendProfile");
    expect(rejection(manifest({ formatId: "csvProbe", functions: { "csvProbe.open": "open", "csvProbe.recognize": "control" } })))
      .toContain("lowercase alphanumeric");
    expect(rejection(manifest({ schemaVersion: "prisena-format-plugin-source-v8" }))).toContain("v13");
    expect(rejection(manifest({ schemaVersion: "prisena-format-plugin-source-v12" }))).toContain("v13");
    expect(rejection(manifest({ capabilities: [] }))).toContain("must include open");
    expect(rejection(manifest({ functions: { "csvprobe.open": "open" } }))).toContain("requires csvprobe.recognize");
    expect(rejection(manifest({ functions: { "csvprobe.open": "open", "other.recognize": "control" } })))
      .toContain("must be csvprobe.<kebab-name>");
    expect(rejection(manifest({ functions: { "csvprobe.recognize": "control", "csvprobe.open": "open" } }))).toContain("sorted");
    expect(rejection(manifest({ capabilities: ["open", "query"] }))).toContain("requires csvprobe.query");
    expect(rejection(manifest({
      functions: { "csvprobe.open": "open", "csvprobe.query": "engineExecution", "csvprobe.recognize": "control" },
    }))).toContain("requires capability query");
    expect(rejection(manifest({ functions: { ...OPEN_FUNCTIONS, "csvprobe.schema": "retainedProjection" } })))
      .toContain("requires capability metadataPreview");
    expect(rejection(manifest({ capabilities: ["open", "metadataPreview"] }))).toContain("no metadata Function");
    // A frontend module alone is admitted: block renderers and SQL defaults
    // need no Generator; Generator options exist exactly with Generate.
    // Entries are relative to the plugin's directory and stated as repository paths.
    expect(parseManifest(manifest({ frontend: { entry: "frontend/csvprobe.ts", moduleExport: "csvProbe" } })).frontend)
      .toEqual({ entry: "plugins/formats/csv-probe/frontend/csvprobe.ts", moduleExport: "csvProbe" });
    expect(rejection(manifest({ frontend: { entry: "src/formats/frontend/csvprobe.ts", moduleExport: "csvProbe" } })))
      .toContain("under the plugin's frontend/");
    expect(rejection(manifest({ frontend: { entry: "frontend/../../parquet/frontend/parquet.ts", moduleExport: "csvProbe" } })))
      .toContain("normalized repository-relative path");
    expect(rejection(manifest({ frontend: { entry: "generator/csvprobe.ts", moduleExport: "csvProbe" } })))
      .toContain("under the plugin's frontend/");
    expect(rejection(manifest({ generator: { entry: "generator/csvprobe.ts", moduleExport: "csvProbeGenerator" } })))
      .toContain("declares generate exactly when it names generator options");
    expect(rejection(manifest({ targetKind: "csv-probe-file" }))).toContain("targetKind");
    expect(rejection(manifest({ targetShape: "table" }))).toContain("targetShape");
    expect(rejection(manifest({ recognition: { extensions: ["csv"] } }))).toContain("recognition.extensions");
    // The Host refuses a plugin without an extension, so the generator does too.
    expect(rejection(manifest({ recognition: { extensions: [] } }))).toContain("at least one extension");
    expect(rejection(manifest({ recognition: { extensions: [".csv"], magic: { start: "0xZZ" } } }))).toContain("hex");
    // The native crate's place is fixed (`native/`); the declaration names its adapter struct.
    expect(rejection(manifest({ native: { adapter: { entry: "src/x.rs", factory: "X" } } }))).toContain("native.adapter is invalid");
    expect(rejection(manifest({ native: { adapter: "csvProbeAdapter" } }))).toContain("native.adapter is invalid");
    // What a local Open's metadata capture counts is optional, and closed.
    const progress = { label: "workspace.openFile", detail: "workspace.openFileHelp", icon: "dataFile" };
    expect(parseManifest(manifest()).open.progress).toBeNull();
    expect(parseManifest(manifest({ open: { ...manifest().open as object, progress } })).open.progress).toEqual(progress);
    expect(rejection(manifest({ open: { ...manifest().open as object, progress: { ...progress, unit: "x" } } })))
      .toContain("unknown field unit");
    expect(rejection(manifest({ open: { ...manifest().open as object, progress: { label: progress.label, icon: "dataFile" } } })))
      .toContain("open.progress");
  });

  test("each Function declares how it runs, and the plugin what it reads", () => {
    const metadata = (functionClass: string) => manifest({
      capabilities: ["open", "metadataPreview"],
      functions: { "csvprobe.dictionary": functionClass, ...OPEN_FUNCTIONS },
    });
    expect(parseManifest(metadata("retainedProjection")).functionClasses["csvprobe.dictionary"]).toBe("retainedProjection");
    expect(parseManifest(metadata("liveRead")).functionClasses["csvprobe.dictionary"]).toBe("liveRead");
    expect(rejection(metadata("generation"))).toContain("must be retainedProjection or liveRead");
    expect(rejection(metadata("projection"))).toContain("must be one of open, control");
    // A capability's own Function runs as its fixed class.
    expect(rejection(manifest({ functions: { "csvprobe.open": "liveRead", "csvprobe.recognize": "control" } })))
      .toContain("csvprobe.open must be open");
    expect(rejection(manifest({ functions: { "csvprobe.open": "open", "csvprobe.recognize": "open" } })))
      .toContain("csvprobe.recognize must be control");
    expect(rejection(manifest({ functions: ["csvprobe.open", "csvprobe.recognize"] }))).toContain("object of Function id to class");
    // A name becomes a Rust method, so keywords and the Session methods are refused.
    expect(rejection(manifest({
      capabilities: ["open", "metadataPreview"],
      functions: { ...OPEN_FUNCTIONS, "csvprobe.type": "retainedProjection" },
    }))).toContain("cannot name a Rust method");
    expect(rejection(manifest({
      capabilities: ["open", "metadataPreview"],
      functions: { ...OPEN_FUNCTIONS, "csvprobe.release-session": "retainedProjection" },
    }))).toContain("cannot name a Rust method");

    expect(parseManifest(manifest({ sources: ["localFile", "localDirectory"] })).sources)
      .toEqual(["localFile", "localDirectory"]);
    expect(rejection(manifest({ sources: [] }))).toContain("at least one source");
    expect(rejection(manifest({ sources: ["localDirectory", "localFile"] }))).toContain("distinct and in the order");
    expect(rejection(manifest({ sources: ["localFile", "localFile"] }))).toContain("distinct and in the order");
    expect(rejection(manifest({ sources: ["s3"] }))).toContain("sources[0]");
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
    const cases: [readonly Record<string, unknown>[], string][] = [
      [[manifest(), manifest({ id: "csv-probe-two", open: { ...manifest().open as object, order: 200 } })],
        "repeats open.order"],
      [[manifest(), manifest({ id: "csv-probe-two", targetKind: "csvProbeTable", open: { ...manifest().open as object, order: 201 } })],
        "disagrees"],
      [[manifest(), manifest({ id: "other", formatId: "other", functions: { "other.open": "open", "other.recognize": "control" }, open: { ...manifest().open as object, order: 201 } })],
        "reuses target kind"],
      [[manifest({ open: { ...manifest().open as object, label: "app.unknownLabel" } })], "unknown message app.unknownLabel"],
      [[manifest({ open: { ...manifest().open as object, icon: "noSuchIcon" } })], "unknown icon noSuchIcon"],
      [[manifest({ open: { ...manifest().open as object,
        progress: { label: "workspace.openFile", detail: "app.noSuchDetail", icon: "dataFile" } } })],
        "unknown message app.noSuchDetail"],
      [[manifest({ open: { ...manifest().open as object,
        progress: { label: "workspace.openFile", detail: "workspace.openFileHelp", icon: "noSuchUnit" } } })],
        "unknown icon noSuchUnit"],
      [[manifest({ native: { adapter: "Missing" } })], "defines no struct Missing"],
    ];
    // The native crate is the plugin's own package and includes its declaration.
    const misnamed = fixture([manifest()]);
    const undeclared = fixture([manifest()]);
    const stray = fixture([manifest()]);
    try {
      misnamed.write("plugins/formats/csv-probe/native/Cargo.toml", '[package]\nname = "prisena-csv-probe"\n');
      expect(() => validateManifests(misnamed.root, loadManifests(misnamed.root))).toThrow("must be the package prisena-plugin-csv-probe");
      undeclared.write("plugins/formats/csv-probe/native/src/lib.rs", "pub(crate) struct CsvProbeAdapter;\n");
      expect(() => validateManifests(undeclared.root, loadManifests(undeclared.root))).toThrow("must include its generated declaration.generated.rs");
      // Its frontend sources sit beside it; nothing else does.
      stray.write("plugins/formats/csv-probe/frontend/csvprobe.ts", "export const csvProbe = {};\n");
      stray.write("plugins/formats/csv-probe/generator/options.ts", "export const options = {};\n");
      stray.write("plugins/formats/csv-probe/i18n/en.ts", "export const messages = {};\n");
      expect(loadManifests(stray.root).map((value) => value.id)).toEqual(["csv-probe"]);
      stray.write("plugins/formats/csv-probe/notes.md", "\n");
      expect(() => loadManifests(stray.root)).toThrow("contains undeclared files: notes.md");
    } finally {
      for (const repository of [misnamed, undeclared, stray]) repository.close();
    }
    // Payload types the schema export compiles sit in an optional crate of
    // their own, the plugin's package with a `-wire` suffix.
    const wire = fixture([manifest()]);
    try {
      wire.write("plugins/formats/csv-probe/wire/src/lib.rs", "pub mod payload;\n");
      expect(() => validateManifests(wire.root, loadManifests(wire.root)))
        .toThrow("wire crate plugins/formats/csv-probe/wire/Cargo.toml does not exist");
      wire.write("plugins/formats/csv-probe/wire/Cargo.toml", '[package]\nname = "prisena-csv-probe-wire"\n');
      expect(() => validateManifests(wire.root, loadManifests(wire.root)))
        .toThrow("must be the package prisena-plugin-csv-probe-wire");
      wire.write("plugins/formats/csv-probe/wire/Cargo.toml", '[package]\nname = "prisena-plugin-csv-probe-wire"\n');
      validateManifests(wire.root, loadManifests(wire.root));
    } finally {
      wire.close();
    }
    // A declared entry must exist in the plugin's directory and export its symbol.
    const entries = fixture([manifest({ frontend: { entry: "frontend/csvprobe.ts", moduleExport: "csvProbe" } })]);
    try {
      expect(() => validateManifests(entries.root, loadManifests(entries.root)))
        .toThrow("frontend plugins/formats/csv-probe/frontend/csvprobe.ts does not exist");
      entries.write("plugins/formats/csv-probe/frontend/csvprobe.ts", "export const other = {};\n");
      expect(() => validateManifests(entries.root, loadManifests(entries.root))).toThrow("does not export csvProbe");
      entries.write("plugins/formats/csv-probe/frontend/csvprobe.ts", "export const csvProbe = {};\n");
      validateManifests(entries.root, loadManifests(entries.root));
    } finally {
      entries.close();
    }
    for (const [manifests, message] of cases) {
      const repository = fixture(manifests);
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
      const worker = outputs.get(OUTPUTS.workerFactories) ?? "";
      expect(worker).toContain('#[cfg(feature = "plugin-csv-probe")]');
      expect(worker).toContain("manifest: prisena_plugin_csv_probe::MANIFEST,");
      expect(worker).toContain("create: prisena_plugin_csv_probe::create,");
      const declaration = outputs.get(declarationOutput("csv-probe")) ?? "";
      expect(declaration).toContain("Arc::new(CsvProbePlugin(crate::CsvProbeAdapter::new(admission)))");
    } finally {
      repository.close();
    }
  });

  test("each native crate gets the trait of its declared Functions", () => {
    const repository = fixture([manifest({
      capabilities: ["open", "metadataPreview", "dataPreview", "query"],
      functions: {
        "csvprobe.open": "open",
        "csvprobe.page-index": "liveRead",
        "csvprobe.preview": "liveRead",
        "csvprobe.query": "engineExecution",
        "csvprobe.recognize": "control",
        "csvprobe.schema": "retainedProjection",
      },
      sources: ["localFile", "localDirectory"],
    })]);
    try {
      const worker = renderOutputs(repository.root).find((file) => file.path === declarationOutput("csv-probe"))!.content;
      expect(declarationOutput("csv-probe")).toBe("plugins/formats/csv-probe/native/src/declaration.generated.rs");
      expect(worker).toContain("pub const MANIFEST: PluginManifest = PluginManifest {");
      expect(worker).toContain("pub(crate) trait CsvProbeFunctions: PluginSessions {");
      expect(worker).toMatch(/fn local_live_read_profile\(\s*&self,\s*_operation_key: &str,?\s*\) -> Option<LocalLiveReadProfile> \{\s*None\s*\}/);
      expect(worker).toContain("self.0.local_live_read_profile(operation_key)");
      expect(worker).toContain("self.0.execute_local_live_read(job, context, actual)");
      expect(worker).toContain('AdapterFailure::new("unsupported", "local-live-read")');
      // One method per Function, named after it; Recognition is the Host's.
      expect(worker).toMatch(/fn page_index\(\s*&self,\s*job: AdapterJob,\s*context: JobExecutionContext,?\s*\)/);
      expect(worker).toMatch(/fn query\(\s*&self,\s*session_id: &str,\s*request: QueryTableRequest<'_>,?\s*\)/);
      expect(worker).toMatch(/fn schema\(\s*&self,\s*request: RetainedProjectionRequest,?\s*\)/);
      expect(worker).not.toContain("fn recognize");
      // Each operation key is the Function id at v1.
      expect(worker).toContain('"csvprobe.page-index.v1" => self.0.page_index(job, context),');
      expect(worker).toContain('"csvprobe.schema.v1" => self.0.schema(request),');
      expect(worker).toContain("self.0.query(session_id, request)");
      expect(worker).toContain("class: OperationClassV1::EngineExecution");
      expect(worker).toMatch(/source_authorities: &\[\s*OperationAuthorityKindV1::LocalFileRead,\s*OperationAuthorityKindV1::LocalDirectoryRead,?\s*\]/);
    } finally {
      repository.close();
    }
  });

  test("a Query plugin may add boolean switches the Worker applies by DataFusion key", () => {
    const query = {
      capabilities: ["open", "query"],
      functions: { "csvprobe.open": "open", "csvprobe.query": "engineExecution", "csvprobe.recognize": "control" },
    };
    const setting = {
      key: "csvprobeTrim",
      kind: "boolean",
      displayName: "Trim fields",
      default: true,
      label: "workspace.openFile",
      description: "workspace.openFileHelp",
      engineKeys: ["datafusion.catalog.has_header"],
    };
    const { kind: _kind, ...declared } = setting;
    expect(parseManifest(manifest({ ...query, querySettings: [setting] })).querySettings)
      .toEqual([{ ...declared, note: null }]);
    expect(parseManifest(manifest()).querySettings).toEqual([]);
    expect(rejection(manifest({ querySettings: [setting] }))).toContain("require capability query");
    expect(rejection(manifest({ ...query, querySettings: [] }))).toContain("non-empty array");
    for (const key of ["batchSize", "executorThreads"]) {
      expect(rejection(manifest({ ...query, querySettings: [{ ...setting, key }] })))
        .toContain("the engine's own setting");
    }
    expect(rejection(manifest({ ...query, querySettings: [{ ...setting, kind: "integer" }] }))).toContain("kind");
    expect(rejection(manifest({ ...query, querySettings: [{ ...setting, engineKeys: [] }] })))
      .toContain("at least one DataFusion key");
    expect(rejection(manifest({ ...query, querySettings: [{ ...setting, engineKeys: ["execution.batch_size"] }] })))
      .toContain("engineKeys[0] is invalid");
    expect(rejection(manifest({ ...query, querySettings: [setting, setting] }))).toContain("repeat a key");

    // Its words exist, and two plugins sharing a key share its declaration.
    const unknownWords = fixture([manifest({ ...query, querySettings: [{ ...setting, note: "app.noSuchNote" }] })]);
    const disagreeing = fixture([
      manifest({ ...query, querySettings: [setting] }),
      manifest({
        ...query, id: "csv-probe-two", open: { ...manifest().open as object, order: 201 },
        querySettings: [{ ...setting, default: false }],
      }),
    ]);
    const rendered = fixture([manifest({ ...query, querySettings: [setting] })]);
    try {
      expect(() => validateManifests(unknownWords.root, loadManifests(unknownWords.root))).toThrow("unknown message app.noSuchNote");
      expect(() => validateManifests(disagreeing.root, loadManifests(disagreeing.root)))
        .toThrow("declares query setting csvprobeTrim unlike csv-probe");
      const outputs = new Map(renderOutputs(rendered.root).map((file) => [file.path, file.content]));
      expect(outputs.get(declarationOutput("csv-probe"))).toMatch(
        /query_settings: &\[DeclaredQuerySetting \{\s*key: "csvprobeTrim",\s*display_name: "Trim fields",\s*default: true,\s*engine_keys: &\["datafusion\.catalog\.has_header"\],?\s*\}\]/,
      );
      expect(outputs.get(OUTPUTS.manifests)).toMatch(/"engineKeys": \[\s*"datafusion\.catalog\.has_header"\s*\]/);
    } finally {
      for (const repository of [unknownWords, disagreeing, rendered]) repository.close();
    }
  });

  test("a plugin's structural levels take the palette slots in order", () => {
    const levels = [{ id: "record", icons: ["rowGroup"] }, { id: "field", icons: ["columnChunk", "columns"] }];
    expect(parseManifest(manifest({ levels })).levels).toEqual(levels);
    expect(parseManifest(manifest()).levels).toEqual([]);
    expect(rejection(manifest({ levels: [] }))).toContain("one per palette slot");
    expect(rejection(manifest({ levels: [...levels, ...levels.map((level, index) => ({ ...level, id: `more${index}` })), { id: "fifth", icons: ["page"] }] })))
      .toContain(`at most ${LEVEL_SLOTS}`);
    expect(rejection(manifest({ levels: [levels[0], levels[0]] }))).toContain("repeat an id");
    expect(rejection(manifest({ levels: [levels[0], { id: "field", icons: ["rowGroup"] }] }))).toContain("an icon twice");
    // The target's own icon is drawn as the file, never as a level.
    expect(rejection(manifest({ levels: [{ id: "record", icons: ["dataFile"] }] }))).toContain("names the target icon dataFile");
    expect(rejection(manifest({ levels: [{ id: "record", icons: [] }] }))).toContain("at least one icon");

    // Its icons are bound, and across plugins an id or an icon is one slot,
    // and no target's icon.
    const write = (repository: ReturnType<typeof fixture>) => repository.write("src/generated/semanticMarks.ts",
      'export const WORKBENCH_ICON_BINDINGS = {\n  "dataFile": {},\n  "rowGroup": {},\n  "columnChunk": {},\n  "columns": {},\n  "csvFile": {},\n};\n');
    const unbound = fixture([manifest({ levels: [{ id: "record", icons: ["noSuchIcon"] }] })]);
    const moved = fixture([
      manifest({ levels }),
      manifest({ id: "csv-probe-two", open: { ...manifest().open as object, order: 201 }, levels: [levels[1]] }),
    ]);
    const target = fixture([
      manifest({ levels }),
      manifest({ id: "csv-probe-two", open: { ...manifest().open as object, order: 201, icon: "rowGroup" } }),
    ]);
    const rendered = fixture([manifest({ levels })]);
    try {
      for (const repository of [unbound, moved, target, rendered]) write(repository);
      expect(() => validateManifests(unbound.root, loadManifests(unbound.root))).toThrow("names unknown icon noSuchIcon");
      expect(() => validateManifests(moved.root, loadManifests(moved.root))).toThrow("draws level field in slot 1, but csv-probe in slot 2");
      expect(() => validateManifests(target.root, loadManifests(target.root))).toThrow("draws icon rowGroup as a level, but it is csv-probe-two's target icon");
      const outputs = new Map(renderOutputs(rendered.root).map((file) => [file.path, file.content]));
      expect(outputs.get(declarationOutput("csv-probe"))).toMatch(/levels: &\["record", "field"\]/);
      expect(outputs.get(OUTPUTS.manifests)).toMatch(/"levels": \[\s*\{\s*"id": "record",\s*"icons": \[\s*"rowGroup"\s*\]/);
    } finally {
      for (const repository of [unbound, moved, target, rendered]) repository.close();
    }
  });

  test("a plugin declares Generate exactly when it names its Generator options", () => {
    const generate = {
      capabilities: ["open", "generate"],
      functions: { "csvprobe.generate": "generation", ...OPEN_FUNCTIONS },
    };
    expect(rejection(manifest(generate))).toContain("declares generate exactly when it names generator options");
    // The options are the plugin's own; a frontend module is not required.
    const declared = parseManifest(manifest({
      ...generate,
      generator: { entry: "generator/csvprobe.ts", moduleExport: "csvProbeGenerator" },
    }));
    expect(declared.frontend).toBeNull();
    expect(declared.generator?.moduleExport).toBe("csvProbeGenerator");
  });

  test("a plugin's own messages are merged into the catalog it is selected into", () => {
    const messages = { entry: "i18n/en.ts", moduleExport: "csvProbeMessages" };
    expect(parseManifest(manifest({ messages })).messages)
      .toEqual({ entry: "plugins/formats/csv-probe/i18n/en.ts", moduleExport: "csvProbeMessages" });
    expect(parseManifest(manifest()).messages).toBeNull();
    expect(rejection(manifest({ messages: { entry: "frontend/en.ts", moduleExport: "csvProbeMessages" } })))
      .toContain("under the plugin's i18n/");

    // A key the declaration names may be the plugin's own.
    const own = { ...manifest().open as object, label: "csvProbe.openLabel" };
    const repository = fixture([manifest({ messages, open: own })]);
    try {
      expect(() => validateManifests(repository.root, loadManifests(repository.root)))
        .toThrow("messages plugins/formats/csv-probe/i18n/en.ts does not exist");
      repository.write("plugins/formats/csv-probe/i18n/en.ts", "export const csvProbeMessages = {} as const;\n");
      expect(() => validateManifests(repository.root, loadManifests(repository.root)))
        .toThrow("unknown message csvProbe.openLabel");
      repository.write("plugins/formats/csv-probe/i18n/en.ts",
        'export const csvProbeMessages = { "csvProbe.openLabel": "CSV probe" } as const;\n');
      const outputs = new Map(renderOutputs(repository.root).map((file) => [file.path, file.content]));
      const registration = outputs.get(OUTPUTS.messages) ?? "";
      expect(registration).toContain(
        'import { csvProbeMessages as messages0 } from "../../plugins/formats/csv-probe/i18n/en";');
      // Every catalog pair is checked disjoint when TypeScript compiles it.
      expect(registration).toContain("export type PluginMessagesAreDisjoint = [Disjoint<Shared<typeof en, typeof messages0>>];");
      expect(registration).toContain("export type PluginMessages = typeof messages0;");
      expect(registration).toContain("...(PLUGIN_SELECTED_CSV_PROBE ? messages0 : {}),");
    } finally {
      repository.close();
    }
  });
  test("directory targets declare bounded literal AND markers and generic pickers", () => {
    const directory = (recognition: unknown, overrides: Record<string, unknown> = {}) => manifest({
      targetKind: "csvProbeTable", targetShape: "directory", sources: ["localDirectory"],
      recognition, open: { ...manifest().open as object, picker: "directory" }, ...overrides,
    });
    expect(rejection(manifest({ schemaVersion: "prisena-format-plugin-source-v9" }))).toContain("v13");
    const recognition = { directory: { markers: [{ path: "meta", kind: "directory" }, { path: "meta/hint", kind: "file" }] } };
    expect(parseManifest(directory(recognition)).recognition.directory?.markers).toHaveLength(2);
    expect(parseManifest(directory(recognition, { open: { ...manifest().open as object, picker: "tableWithMetadata" } })).open.picker).toBe("tableWithMetadata");
    expect(rejection(manifest({ recognition }))).toContain("directory target");
    expect(rejection(directory({ extensions: [".csv"] }))).toContain("directory recognition");
    expect(rejection(directory({ ...recognition, extensions: [] }))).toContain("no file rules");
    expect(rejection(directory({ ...recognition, magic: {} }))).toContain("no file rules");
    expect(rejection(directory({ directory: { markers: [] } }))).toContain("1–4");
    expect(rejection(directory({ directory: { markers: Array.from({ length: 5 }, (_, index) => ({ path: `m${index}`, kind: "file" })) } }))).toContain("1–4");
    expect(parseManifest(directory({ directory: { markers: Array.from({ length: 4 }, (_, index) => ({ path: `m${index}`, kind: "file" })) } })).recognition.directory?.markers).toHaveLength(4);
    for (const path of ["", "/root", "../meta", "./meta", "a/../b", "a/./b", "a//b", "a/", "a\\b", "file:meta", "a\u0000b", "a/b/c/d/e", "x".repeat(129)]) {
      expect(rejection(directory({ directory: { markers: [{ path, kind: "file" }] } }))).toContain("marker path");
    }
    const exact = ["a".repeat(128), "b".repeat(128), "c".repeat(128), "d".repeat(125)].join("/");
    expect(new TextEncoder().encode(exact)).toHaveLength(512);
    expect(parseManifest(directory({ directory: { markers: [{ path: exact, kind: "file" }] } }))).toBeDefined();
    expect(rejection(directory({ directory: { markers: [{ path: `${exact}x`, kind: "file" }] } }))).toContain("marker path");
    expect(parseManifest(directory({ directory: { markers: [{ path: "é".repeat(64), kind: "file" }] } }))).toBeDefined();
    expect(rejection(directory({ directory: { markers: [{ path: "é".repeat(65), kind: "file" }] } }))).toContain("marker path");
    expect(rejection(directory({ directory: { markers: [{ path: "meta", kind: "file" }, { path: "meta", kind: "directory" }] } }))).toContain("unique");
    expect(rejection(directory({ directory: { markers: [{ path: "meta", kind: "link" }] } }))).toContain("marker kind");
    expect(rejection(directory({ directory: { markers: [{ path: "meta", kind: "file", optional: true }] } }))).toContain("unknown field optional");
    expect(rejection(directory(recognition, { sources: ["localFile"] }))).toContain("localDirectory");
    expect(rejection(directory(recognition, { open: { ...manifest().open as object, picker: "file" } }))).toContain("targetShape");
    // File plugins retain directory-member access, such as Parquet children.
    expect(parseManifest(manifest({ sources: ["localFile", "localDirectory"] }))).toBeDefined();
    const f = fixture([directory(recognition)]);
    try {
      const generated = renderOutputs(f.root);
      const native = generated.find((file) => file.path.endsWith("declaration.generated.rs"))!.content;
      expect(native).toContain("PluginRecognitionMarker");
      expect(native).toMatch(/path: "meta",\s+kind: RecognitionMarkerKindV1::Directory/);
      expect(native).toMatch(/path: "meta\/hint",\s+kind: RecognitionMarkerKindV1::File/);
      expect(native).toContain("extensions: &[]");
    } finally { f.close(); }
  });

});
