import { expect, test } from "bun:test";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

const csvSelections = ["plugin-csv", "plugin-csv,query", "plugin-csv,generate", "plugin-csv,query,generate"];
const tableSelections = csvSelections.map((features) => features.replace("plugin-csv", "plugin-table-probe"));
const demoSelections = csvSelections.map((features) => features.replace("plugin-csv", "plugin-demo"));
const parquetSelections = csvSelections.map((features) => features.replace("plugin-csv", "plugin-parquet"));
const composed = "plugin-csv,plugin-table-probe,query,generate";
const fullSelections = [
  ...csvSelections, ...tableSelections, composed, `${composed},query-test-controls,developer-detail`,
  "plugin-csv,query,developer-detail,remote-sources",
];

const cargoFixture = `#!/bin/bash
set -eu
printf '%s\\n' "$*" >> "$PRISENA_TEST_CARGO_LOG"
case "$1" in
  metadata) cat metadata.json ;;
  tree)
    shift
    while [[ "$1" != --features ]]; do shift; done
    case ",$2," in
      *,plugin-csv,*) printf '%s\\n' 'prisena-plugin-csv v0.1.0' 'prisena-csv v0.1.0' ;;
    esac
    case ",$2," in
      *,plugin-table-probe,*) printf '%s\\n' 'prisena-plugin-table-probe v0.1.0' 'prisena-table v0.1.0' ;;
    esac
    case ",$2," in
      *,plugin-parquet,*) printf '%s\\n' 'prisena-plugin-parquet v0.1.0' ;;
    esac
    case ",$2," in
      *,plugin-demo,*) printf '%s\\n' 'prisena-plugin-demo v0.1.0' ;;
    esac
    if [[ "$4" == normal,build && "\${PRISENA_TEST_GRAPH_LEAK:-}" == 1 ]]; then
      printf '%s\\n' 'prisena-plugin-table-probe v0.1.0'
    fi
    if [[ "$4" == normal,build && ",$2," == *,remote-sources,* && "\${PRISENA_TEST_REMOTE_GRAPH_LEAK:-}" == 1 ]]; then
      printf '%s\\n' 'prisena-storage-access v0.1.0'
    fi
    if [[ "$4" == normal,build,dev && "\${PRISENA_TEST_DEV_GRAPH_LEAK:-}" == 1 ]]; then
      printf '%s\\n' 'prisena-plugin-table-probe v0.1.0' 'deltalake-core v1.1.2'
    fi
    if [[ "\${7:-}" == --format ]]; then
      printf '%s\\n' 'arrow v59.3.0|csv' 'datafusion v55.1.0|sql' 'parquet v59.3.0|arrow' 'tonic v0.14.6|transport'
      if [[ ",$2," == *,prisena-plugin-harness/cli,* && "\${PRISENA_TEST_ENGINE_DRIFT:-}" == 1 ]]; then
        printf '%s\\n' 'tokio v1.53.1|net'
      else
        printf '%s\\n' 'tokio v1.53.1|net,signal'
      fi
    fi
    ;;
esac
`;

function workerSelections(commands: string[], verb: "test" | "clippy") {
  return commands
    .filter((command) => command.startsWith(`${verb} --locked -p prisena-default-worker `))
    .map((command) => command.split("--features ")[1]!.split(" ")[0]);
}

function expectMatrix(commands: string[], selections: string[]) {
  const withSupport = selections.map((features) => `${features},test-support`);
  expect(workerSelections(commands, "test")).toEqual(withSupport);
  expect(workerSelections(commands, "clippy")).toEqual(withSupport);
}

type Fixture = {
  write: (path: string, value: string) => void;
  git: (...args: string[]) => void;
  run: (args: string[], env?: Record<string, string>) => { exitCode: number; stderr: string; commands: string[] };
};

function withFixture(check: (fixture: Fixture) => void, freshPlugin?: "local" | "remoteRange" | "capturedCopy") {
  const directory = mkdtempSync(join(tmpdir(), "prisena worker check-"));
  const root = join(directory, "repo");
  const commandLog = join(directory, "cargo.log");
  const fixtureEnv = { ...process.env, GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null" };
  const remoteSource = freshPlugin !== "local" ? freshPlugin : undefined;

  function git(...args: string[]) {
    const result = Bun.spawnSync(["git", "-c", "user.name=Prisena Test", "-c", "user.email=test@example.invalid",
      "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", ...args], { cwd: root, env: fixtureEnv });
    if (result.exitCode !== 0) throw new Error(result.stderr.toString());
  }

  function write(path: string, value: string) {
    const output = join(root, path);
    mkdirSync(dirname(output), { recursive: true });
    writeFileSync(output, value);
  }

  function run(args: string[], env?: Record<string, string>) {
    writeFileSync(commandLog, "");
    const result = Bun.spawnSync(["/bin/bash", join(root, "scripts/check-default-worker.sh"), ...args], {
      cwd: directory,
      env: { ...fixtureEnv, ...env, PATH: `${join(root, "bin")}:/usr/bin:/bin`, PRISENA_TEST_CARGO_LOG: commandLog },
    });
    return {
      exitCode: result.exitCode,
      stderr: result.stderr.toString(),
      commands: readFileSync(commandLog, "utf8").trim().split("\n").filter(Boolean),
    };
  }

  try {
    write("plugins/formats/csv/plugin.json", '{"id":"csv","formatId":"csv","sources":["localFile","remoteRange"]}');
    write("plugins/formats/table-probe/plugin.json", '{"id":"table-probe","formatId":"table","sources":["localDirectory"]}');
    if (freshPlugin) {
      write("plugins/formats/parquet/plugin.json", '{"id":"parquet","formatId":"parquet","sources":["localFile"]}');
    }
    write("plugins/formats/csv/native/src/lib.rs", "// CSV\n");
    write("plugins/formats/csv/native/src/declaration.generated.rs", "// generated\n");
    write("crates/prisena-plugin-sdk/src/lib.rs", "// shared SDK\n");
    write("Cargo.lock", "# locked\n");
    write(".gitignore", "/target/\n");
    write("metadata.json", JSON.stringify({ packages: [
      { name: "prisena-default-worker", features: {
        default: ["lifecycle-test-adapter"], "lifecycle-test-adapter": [], "query-test-controls": [],
        "developer-detail": ["prisena-format-worker-runtime/developer-detail", "dep:regex-syntax"], query: [], generate: [],
        "worker-memory-ceiling": ["prisena-format-worker-runtime/worker-memory-ceiling"],
        "remote-sources": ["prisena-plugin-csv?/remote-sources", ...(remoteSource ? ["prisena-plugin-demo?/remote-sources"] : [])],
        "test-support": ["prisena-plugin-table-probe?/test-support"],
        "plugin-csv": ["dep:prisena-plugin-csv"], "plugin-table-probe": ["dep:prisena-plugin-table-probe"],
        ...(freshPlugin ? { "plugin-parquet": ["dep:prisena-plugin-parquet"], "plugin-demo": ["dep:prisena-plugin-demo"] } : {}),
      } },
      { name: "prisena-plugin-csv", features: { "remote-sources": [] } },
      { name: "prisena-plugin-table-probe", features: { "test-support": [] } },
      { name: "prisena-csv" },
      { name: "prisena-table" },
      ...(freshPlugin ? [
        { name: "prisena-plugin-demo", features: remoteSource ? { "remote-sources": [] } : {} },
        { name: "prisena-plugin-parquet", features: {} },
      ] : []),
    ] }));
    mkdirSync(join(root, "bin"));
    writeFileSync(join(root, "bin/cargo"), cargoFixture, { mode: 0o755 });
    if (freshPlugin) {
      // The audit's real path/content checks are tested in the probe.
      writeFileSync(join(root, "bin/bun"), `#!/bin/bash
set -eu
test "$1" = run
test "$2" = scripts/extension-probe.ts
test "$3" = --audit
test "$5" = demo
if [[ -n "\${PRISENA_TEST_EXTENSION_REJECT_PATH:-}" ]]; then
  printf 'Shared handwritten change at %s.\\n' "$PRISENA_TEST_EXTENSION_REJECT_PATH" >&2
  exit 1
fi
`, { mode: 0o755 });
    }
    mkdirSync(join(root, "scripts"));
    copyFileSync(new URL("../scripts/check-default-worker.sh", import.meta.url), join(root, "scripts/check-default-worker.sh"));
    git("init", "-q");
    git("add", ".");
    git("commit", "-qm", "fixture baseline");
    git("update-ref", "refs/remotes/origin/main", "HEAD");
    if (freshPlugin) {
      write("plugins/formats/demo/plugin.json", JSON.stringify({
        id: "demo", formatId: "demo", sources: remoteSource ? ["localFile", remoteSource] : ["localFile"],
      }));
    }
    check({ write, git, run });
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

test("the default gate keeps every selection and the combined development coverage", () => withFixture(({ git, run }) => {
  git("update-ref", "-d", "refs/remotes/origin/main");
  const { exitCode, commands } = run([]);
  expect(exitCode).toBe(0);
  expectMatrix(commands, fullSelections);
  expect(commands).toContain("test --locked -p prisena-generator --lib --no-default-features --features parquet-writer");
}));

test("plugin-owned Host tests and native edits use four Worker selections and their isolated libraries", () => withFixture(({ run, write }) => {
  write("plugins/formats/csv/native/src/lib.rs", "// changed CSV\n");
  write("plugins/formats/csv/native/host_tests/more cases.rs", "// untracked plugin test\n");
  write("target/dependency.cache", "ignored\n");
  const { exitCode, commands } = run(["--plugin", "csv"]);
  expect(exitCode).toBe(0);
  expectMatrix(commands, csvSelections);
  expect(commands.filter((command) => command.includes("-p prisena-plugin-") && !command.startsWith("tree"))).toEqual([
    "test --locked -p prisena-plugin-sdk --all-features",
    "test --locked -p prisena-plugin-csv --no-default-features",
    "clippy --locked -p prisena-plugin-csv --all-targets --no-default-features -- -D warnings",
    "test --locked -p prisena-plugin-csv --all-features",
    "clippy --locked -p prisena-plugin-csv --all-targets --all-features -- -D warnings",
    "clippy --locked -p prisena-plugin-sdk --all-targets --all-features -- -D warnings",
  ]);
  expect(commands.some((command) => command.includes("-p prisena-generator"))).toBe(false);
}));

test("another declared plugin gets its native feature modes and four Worker selections", () => withFixture(({ run, git, write }) => {
  write("plugins/formats/table-probe/native/src/lib.rs", "// table plugin\n");
  git("add", "plugins/formats/table-probe/native/src/lib.rs");
  git("commit", "-qm", "change table plugin only");
  const { exitCode, commands } = run(["--plugin", "table-probe"]);
  expect(exitCode).toBe(0);
  expectMatrix(commands, tableSelections);
  expect(commands.filter((command) => command.startsWith("test --locked -p prisena-plugin-table-probe "))).toEqual([
    "test --locked -p prisena-plugin-table-probe --no-default-features",
    "test --locked -p prisena-plugin-table-probe --all-features",
  ]);
  expect(commands).toContain("clippy --locked -p prisena-plugin-table-probe --all-targets --all-features -- -D warnings");
}));

test("a new plugin uses its four selections plus a Parquet composition after audit", () => withFixture(({ run }) => {
  const { exitCode, commands } = run(["--plugin", "demo"]);
  expect(exitCode).toBe(0);
  expectMatrix(commands, [...demoSelections, "plugin-parquet,plugin-demo,query,generate"]);
}, "local"));

test("a fresh plugin with a rejected shared change uses the full gate", () => withFixture(({ run }) => {
  const all = "plugin-csv,plugin-demo,plugin-parquet,plugin-table-probe,query,generate";
  for (const path of [
    "crates/prisena-plugin-sdk/src/lib.rs",
    "crates/prisena-format-worker-runtime/src/job.rs",
    "crates/prisena-format-plugin-contract/src/lib.rs",
  ]) {
    const { exitCode, commands, stderr } = run(["--plugin", "demo"], { PRISENA_TEST_EXTENSION_REJECT_PATH: path });
    expect(exitCode).toBe(0);
    expect(stderr).toContain(path);
    expectMatrix(commands, [
      ...csvSelections, ...demoSelections, ...parquetSelections, ...tableSelections,
      all, `${all},query-test-controls,developer-detail`, "plugin-csv,query,developer-detail,remote-sources",
    ]);
  }
}, "local"));

for (const source of ["remoteRange", "capturedCopy"] as const) {
  test(`a new ${source} plugin uses the full gate and its remote feature selection`, () => withFixture(({ run }) => {
    const { exitCode, commands, stderr } = run(["--plugin", "demo"]);
    expect(exitCode).toBe(0);
    expect(stderr).toContain("A new remote source declaration requires the remote feature selection");
    const all = "plugin-csv,plugin-demo,plugin-parquet,plugin-table-probe,query,generate";
    expectMatrix(commands, [
      ...csvSelections, ...demoSelections, ...parquetSelections, ...tableSelections,
      all, `${all},query-test-controls,developer-detail`, "plugin-csv,query,developer-detail,remote-sources",
      "plugin-demo,query,developer-detail,remote-sources",
    ]);
  }, source));
}

test.each([
  { path: "crates/prisena-plugin-sdk/src/lib.rs", state: "committed" },
  { path: "Cargo.lock", state: "staged" },
  { path: "plugins/formats/csv/native/src/declaration.generated.rs", state: "unstaged" },
  { path: "build-configs/csv-development.json", state: "untracked" },
  { path: "plugins/formats/table-probe/native/src/lib.rs", state: "untracked" },
])("a $state change to $path uses the full gate", ({ path, state }) => withFixture(({ run, write, git }) => {
  write(path, "changed\n");
  if (state === "committed" || state === "staged") git("add", path);
  if (state === "committed") git("commit", "-qm", "change shared SDK");
  const { exitCode, commands, stderr } = run(["--plugin", "csv"]);
  expect(exitCode).toBe(0);
  expect(stderr).toContain(path);
  expectMatrix(commands, fullSelections);
}));

test("a missing comparison base uses the full gate", () => withFixture(({ run, git }) => {
  git("update-ref", "-d", "refs/remotes/origin/main");
  const { exitCode, commands, stderr } = run(["--plugin", "csv"]);
  expect(exitCode).toBe(0);
  expect(stderr).toContain("Cannot determine the merge base");
  expectMatrix(commands, fullSelections);
}));

test("an unknown plugin and an incomplete flag fail before Cargo", () => withFixture(({ run }) => {
  const unknown = run(["--plugin", "other"]);
  expect(unknown.exitCode).toBe(2);
  expect(unknown.stderr).toContain("Unknown format plugin other");
  expect(unknown.commands).toEqual([]);
  const missing = run(["--plugin"]);
  expect(missing.exitCode).toBe(2);
  expect(missing.stderr).toContain("Usage:");
  expect(missing.commands).toEqual([]);
}));

test("an unselected native crate in the scoped production graph fails the gate", () => withFixture(({ run }) => {
  const { exitCode, stderr, commands } = run(["--plugin", "csv"], { PRISENA_TEST_GRAPH_LEAK: "1" });
  expect(exitCode).toBe(1);
  expect(stderr).toContain("unselected native crate prisena-plugin-table-probe");
  expect(workerSelections(commands, "test")).toEqual([]);
}));

test("a table plugin in the CSV dev graph fails before running the matrix", () => withFixture(({ run }) => {
  const { exitCode, stderr, commands } = run([], { PRISENA_TEST_DEV_GRAPH_LEAK: "1" });
  expect(exitCode).toBe(1);
  expect(stderr).toContain("plugin-csv tests unexpectedly reach unselected native crate prisena-plugin-table-probe");
  expect(workerSelections(commands, "test")).toEqual([]);
}));

test("an opt-in Worker may not link the Host Storage Access Layer", () => withFixture(({ run }) => {
  const { exitCode, stderr, commands } = run([], { PRISENA_TEST_REMOTE_GRAPH_LEAK: "1" });
  expect(exitCode).toBe(1);
  expect(stderr).toContain("prisena-storage-access");
  expect(workerSelections(commands, "test")).toEqual([]);
}));

test("a different engine feature in the CLI fails the graph check", () => withFixture(({ run }) => {
  const { exitCode, stderr, commands } = run([], { PRISENA_TEST_ENGINE_DRIFT: "1" });
  expect(exitCode).toBe(1);
  expect(stderr).toContain("Worker, CLI and Host tests must share engine features for plugin-csv,query,generate");
  expect(workerSelections(commands, "test")).toEqual([]);
}));
