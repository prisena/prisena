import { describe, expect, test } from "bun:test";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

function launchWithExistingDependencies(installFails = false) {
  const root = mkdtempSync(join(tmpdir(), "prisena-dev-launcher-"));
  const bin = join(root, "bin");
  const log = join(root, "commands.log");
  try {
    mkdirSync(bin);
    // Reproduce an existing installation that predates a newly locked package.
    mkdirSync(join(root, "node_modules", ".bin"), { recursive: true });
    copyFileSync(new URL("../run-dev.sh", import.meta.url), join(root, "run-dev.sh"));
    writeFileSync(join(bin, "bun"), `#!/bin/sh
set -eu
printf 'bun %s\\n' "$*" >> "$PRISENA_TEST_COMMAND_LOG"
if [ "$*" = "install --frozen-lockfile" ]; then
  if [ "$PRISENA_TEST_INSTALL_FAILS" = "true" ]; then
    echo "fixture: dependency download failed" >&2
    exit 17
  fi
  mkdir -p node_modules/apache-arrow
  touch node_modules/apache-arrow/package.json
fi
`, { mode: 0o755 });
    writeFileSync(join(bin, "cargo"), "#!/bin/sh\nexit 0\n", { mode: 0o755 });
    writeFileSync(join(root, "node_modules", ".bin", "tauri"), `#!/bin/sh
set -eu
printf 'tauri %s\\n' "$*" >> "$PRISENA_TEST_COMMAND_LOG"
test -f node_modules/apache-arrow/package.json
`, { mode: 0o755 });

    const result = Bun.spawnSync(["/bin/bash", join(root, "run-dev.sh"), "--no-watch"], {
      cwd: tmpdir(),
      env: {
        ...process.env,
        PATH: `${bin}:/usr/bin:/bin`,
        PRISENA_TEST_COMMAND_LOG: log,
        PRISENA_TEST_INSTALL_FAILS: String(installFails),
      },
      stdout: "pipe",
      stderr: "pipe",
    });
    return {
      exitCode: result.exitCode,
      stderr: result.stderr.toString(),
      commands: readFileSync(log, "utf8").trim().split("\n"),
    };
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

describe("native development launcher", () => {
  test("synchronizes an existing dependency directory before building and starting Tauri", () => {
    const result = launchWithExistingDependencies();
    expect(result.exitCode, result.stderr).toBe(0);
    expect(result.commands).toEqual([
      "bun run scripts/check-bun-version.ts",
      "bun install --frozen-lockfile",
      "bun run scripts/build-worker.ts",
      "tauri dev --no-watch",
    ]);
  });

  test("stops before the Worker or Tauri when the locked install fails", () => {
    const result = launchWithExistingDependencies(true);
    expect(result.exitCode).not.toBe(0);
    expect(result.commands).toEqual([
      "bun run scripts/check-bun-version.ts",
      "bun install --frozen-lockfile",
    ]);
    expect(result.stderr).toContain("fixture: dependency download failed");
    expect(result.stderr).toContain("Frontend dependency installation failed");
    expect(result.stderr).not.toContain("commit bun.lock");
  });
});
