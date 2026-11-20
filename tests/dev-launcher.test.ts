import { describe, expect, test } from "bun:test";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

const manifest = await Bun.file(new URL("../package.json", import.meta.url)).json() as {
  packageManager: string;
};
const bunVersion = manifest.packageManager.slice("bun@".length);

interface LaunchOptions {
  buildConfig?: string;
  existingDependencies?: boolean;
  activeBunVersion?: string | null;
  cachedBunVersion?: string;
  downloadedBunVersion?: string;
  installFails?: boolean;
  downloadFails?: boolean;
  rustFails?: boolean;
  xcodeMissing?: boolean;
  customProtoc?: boolean;
}

function fakeBun(version: string): string {
  return `#!/bin/sh
set -eu
if [ "$*" = "--version" ]; then
  printf '%s\\n' '${version}'
  exit 0
fi
printf 'bun %s\\n' "$*" >> "$PRISENA_TEST_COMMAND_LOG"
if [ "$*" = "run scripts/build-worker.ts" ]; then
  printf '%s\\n' "$PRISENA_BUILD_CONFIG" > worker-selection.log
fi
if [ "$*" = "install --frozen-lockfile" ]; then
  if [ "$PRISENA_TEST_INSTALL_FAILS" = "true" ]; then
    echo "fixture: dependency download failed" >&2
    exit 17
  fi
  mkdir -p node_modules/apache-arrow
  touch node_modules/apache-arrow/package.json
  mkdir -p node_modules/.bin
  cp "$PRISENA_TEST_TAURI_SCRIPT" node_modules/.bin/tauri
fi
if [ "\${1-} \${2-} \${3-}" = "run --bun tauri" ]; then
  shift 3
  exec ./node_modules/.bin/tauri "$@"
fi
if [ "\${1-} \${2-}" = "run scripts/selected-tauri.ts" ]; then
  shift 2
  exec ./node_modules/.bin/tauri "$@"
fi
`;
}

function launch(options: LaunchOptions = {}) {
  // A space in the checkout path, an unrelated cwd and spaced CLI arguments
  // also exercise the shell entry point's path and argument handling.
  const root = mkdtempSync(join(tmpdir(), "prisena dev-launcher-"));
  const bin = join(root, "bin");
  const log = join(root, "commands.log");
  const cachedBun = join(root, ".scratch", "dev-tools", `bun-${bunVersion}`, "bin", "bun");
  try {
    mkdirSync(bin);
    if (options.existingDependencies ?? true) {
      mkdirSync(join(root, "node_modules", "outdated-package"), { recursive: true });
    }
    copyFileSync(new URL("../run-dev.sh", import.meta.url), join(root, "run-dev.sh"));
    writeFileSync(join(root, "package.json"), JSON.stringify(manifest, null, 2));
    writeFileSync(log, "");

    const activeVersion = options.activeBunVersion === undefined ? bunVersion : options.activeBunVersion;
    if (activeVersion !== null) {
      writeFileSync(join(bin, "bun"), fakeBun(activeVersion), { mode: 0o755 });
    }
    if (options.cachedBunVersion !== undefined) {
      mkdirSync(dirname(cachedBun), { recursive: true });
      writeFileSync(cachedBun, fakeBun(options.cachedBunVersion), { mode: 0o755 });
    }
    const downloadedBun = join(root, "downloaded-bun");
    writeFileSync(downloadedBun, fakeBun(options.downloadedBunVersion ?? bunVersion));
    writeFileSync(join(bin, "uname"), "#!/bin/sh\nif [ \"$1\" = \"-s\" ]; then echo Darwin; else echo arm64; fi\n", { mode: 0o755 });
    const protoc = options.customProtoc ? join(root, "custom protoc") : join(bin, "protoc");
    writeFileSync(protoc, "#!/bin/sh\necho 'libprotoc 36.2'\n", { mode: 0o755 });
    writeFileSync(join(bin, "xcrun"), `#!/bin/sh
test "$PRISENA_TEST_XCODE_MISSING" != "true"
`, { mode: 0o755 });
    writeFileSync(join(bin, "cargo"), `#!/bin/sh
printf 'cargo %s\\n' "$*" >> "$PRISENA_TEST_COMMAND_LOG"
if [ "$PRISENA_TEST_RUST_FAILS" = "true" ]; then
  echo "fixture: toolchain download failed" >&2
  exit 19
fi
`, { mode: 0o755 });
    writeFileSync(join(bin, "curl"), `#!/bin/sh
set -eu
printf 'curl %s\\n' "$*" >> "$PRISENA_TEST_COMMAND_LOG"
if [ "$PRISENA_TEST_DOWNLOAD_FAILS" = "true" ]; then
  echo "fixture: Bun download failed" >&2
  exit 22
fi
while [ "$#" -gt 0 ]; do
  if [ "$1" = "--output" ]; then touch "$2"; exit 0; fi
  shift
done
exit 1
`, { mode: 0o755 });
    writeFileSync(join(bin, "unzip"), `#!/bin/sh
set -eu
test -f "$2"
cat "$PRISENA_TEST_DOWNLOADED_BUN"
`, { mode: 0o755 });
    const tauriScript = join(root, "fixture-tauri");
    writeFileSync(tauriScript, `#!/bin/sh
set -eu
printf 'tauri %s\\n' "$*" >> "$PRISENA_TEST_COMMAND_LOG"
test -f node_modules/apache-arrow/package.json
printf '%s\\n' "$@" > arguments.log
printf '%s\\n' "$PRISENA_BUILD_CONFIG" > selection.log
`, { mode: 0o755 });

    const result = Bun.spawnSync(["/bin/bash", join(root, "run-dev.sh"), "--no-watch", "--config", "a config.json"], {
      cwd: tmpdir(),
      env: {
        ...process.env,
        PATH: `${bin}:/usr/bin:/bin`,
        PROTOC: options.customProtoc ? protoc : "protoc",
        PRISENA_BUILD_CONFIG: options.buildConfig,
        PRISENA_TEST_COMMAND_LOG: log,
        PRISENA_TEST_DOWNLOADED_BUN: downloadedBun,
        PRISENA_TEST_TAURI_SCRIPT: tauriScript,
        PRISENA_TEST_INSTALL_FAILS: String(options.installFails ?? false),
        PRISENA_TEST_DOWNLOAD_FAILS: String(options.downloadFails ?? false),
        PRISENA_TEST_RUST_FAILS: String(options.rustFails ?? false),
        PRISENA_TEST_XCODE_MISSING: String(options.xcodeMissing ?? false),
      },
      stdout: "pipe",
      stderr: "pipe",
    });
    const lines = (path: string) => existsSync(path)
      ? readFileSync(path, "utf8").trim().split("\n").filter(Boolean)
      : [];
    return {
      exitCode: result.exitCode,
      stderr: result.stderr.toString(),
      commands: lines(log),
      arguments: lines(join(root, "arguments.log")),
      selection: lines(join(root, "selection.log")),
      workerSelection: lines(join(root, "worker-selection.log")),
      cachedVersion: existsSync(cachedBun)
        ? Bun.spawnSync([cachedBun, "--version"]).stdout.toString().trim()
        : null,
      temporaryDownloads: Array.from(new Bun.Glob(".scratch/dev-tools/**/.download.*").scanSync({ cwd: root, onlyFiles: false })),
    };
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

const successfulCommands = [
  "bun run scripts/check-bun-version.ts",
  "cargo --version",
  "bun install --frozen-lockfile",
  "bun run scripts/build-worker.ts",
  "bun run scripts/selected-tauri.ts dev --no-watch --config a config.json",
  "tauri dev --no-watch --config a config.json",
];

describe("native development launcher", () => {
  test.each([true, false])("synchronizes locked dependencies before native startup (existing install: %s)", (existingDependencies) => {
    const result = launch({ existingDependencies });
    expect(result.exitCode, result.stderr).toBe(0);
    expect(result.commands).toEqual(successfulCommands);
    expect(result.arguments).toEqual(["dev", "--no-watch", "--config", "a config.json"]);
    expect(result.selection).toEqual(["build-configs/all-formats-development.json"]);
    expect(result.workerSelection).toEqual(result.selection);
    expect(result.cachedVersion).toBeNull();
  });

  test("passes an explicit build selection to both the Worker and Tauri", () => {
    const result = launch({ buildConfig: "custom configs/selection.json" });
    expect(result.exitCode, result.stderr).toBe(0);
    expect(result.selection).toEqual(["custom configs/selection.json"]);
    expect(result.workerSelection).toEqual(result.selection);
  });

  test.each([null, "1.0.0"])("prepares a local pinned Bun when the active version is %s", (activeBunVersion) => {
    const result = launch({ activeBunVersion });
    expect(result.exitCode, result.stderr).toBe(0);
    expect(result.commands[0]).toContain(`/bun-v${bunVersion}/bun-darwin-aarch64.zip`);
    expect(result.commands.slice(1)).toEqual(successfulCommands);
    expect(result.cachedVersion).toBe(bunVersion);
    expect(result.temporaryDownloads).toEqual([]);
  });

  test("reuses a local pinned Bun without another download", () => {
    const result = launch({ activeBunVersion: "1.0.0", cachedBunVersion: bunVersion });
    expect(result.exitCode, result.stderr).toBe(0);
    expect(result.commands).toEqual(successfulCommands);
  });

  test("honors a custom PROTOC executable with spaces in its path", () => {
    const result = launch({ customProtoc: true });
    expect(result.exitCode, result.stderr).toBe(0);
    expect(result.commands).toEqual(successfulCommands);
  });

  test("stops and removes temporary files when the Bun download fails", () => {
    const result = launch({ activeBunVersion: null, downloadFails: true });
    expect(result.exitCode).not.toBe(0);
    expect(result.stderr).toContain("fixture: Bun download failed");
    expect(result.commands).toHaveLength(1);
    expect(result.cachedVersion).toBeNull();
    expect(result.temporaryDownloads).toEqual([]);
  });

  test("rejects a downloaded binary with a different version", () => {
    const result = launch({ activeBunVersion: null, downloadedBunVersion: "1.0.0" });
    expect(result.exitCode).not.toBe(0);
    expect(result.stderr).toContain("The downloaded Bun does not match");
    expect(result.cachedVersion).toBeNull();
    expect(result.temporaryDownloads).toEqual([]);
  });

  test("stops before dependency installation when Rust preparation fails", () => {
    const result = launch({ rustFails: true });
    expect(result.exitCode).not.toBe(0);
    expect(result.commands).toEqual(successfulCommands.slice(0, 2));
    expect(result.stderr).toContain("fixture: toolchain download failed");
    expect(result.stderr).toContain("Rust toolchain preparation failed");
  });

  test("reports a missing icon compiler before preparing tools or dependencies", () => {
    const result = launch({ xcodeMissing: true });
    expect(result.exitCode).not.toBe(0);
    expect(result.commands).toEqual([]);
    expect(result.stderr).toContain("Xcode 26.4 or newer is required");
  });

  test("stops before the Worker or Tauri when the locked install fails", () => {
    const result = launch({ installFails: true });
    expect(result.exitCode).not.toBe(0);
    expect(result.commands).toEqual(successfulCommands.slice(0, 3));
    expect(result.stderr).toContain("fixture: dependency download failed");
    expect(result.stderr).toContain("Frontend dependency installation failed");
    expect(result.stderr).not.toContain("commit bun.lock");
  });
});
