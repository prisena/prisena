import { expect, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const launcher = fileURLToPath(new URL("../scripts/selected-tauri.ts", import.meta.url));
const root = fileURLToPath(new URL("..", import.meta.url));

test.each(["dev", "build"])("the %s command derives Host features from the build selection", (command) => {
  const directory = mkdtempSync(join(tmpdir(), "prisena-tauri-feature-"));
  try {
    writeFileSync(join(directory, "bun"), "#!/bin/sh\nprintf '%s\\n' \"$@\"\n", { mode: 0o755 });
    for (const [profile, features] of [
      ["default", []],
      ["loopback-development", ["--features", "remote-sources,development-loopback"]],
    ] as const) {
      const result = Bun.spawnSync([process.execPath, "run", launcher, command, "--config", "native config.json"], {
        cwd: root,
        env: {
          ...process.env,
          PATH: directory + ":" + process.env.PATH,
          PRISENA_BUILD_CONFIG: join(root, "build-configs", profile + ".json"),
        },
      });
      expect(result.exitCode, result.stderr.toString()).toBe(0);
      expect(result.stdout.toString().trimEnd().split("\n")).toEqual([
        "run", "--bun", "tauri", command, ...features, "--config", "native config.json",
      ]);
    }
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});
