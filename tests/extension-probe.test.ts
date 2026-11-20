import { expect, test } from "bun:test";

import { OUTPUTS } from "../scripts/format-plugins";
import { parseProbeArguments, unexpectedExtensionPath } from "../scripts/extension-probe";
import { verifyExtensionLockfile } from "../scripts/extension-lock";

test("probe defaults to an isolated run and accepts a read-only audit", () => {
  expect(parseProbeArguments([])).toEqual({ mode: "probe" });
  expect(parseProbeArguments(["--help"])).toEqual({ mode: "help" });
  expect(parseProbeArguments(["--audit", "main", "test-plugin"]))
    .toEqual({ mode: "audit", baseline: "main", id: "test-plugin" });
});

test("probe arguments reject partial audits and invalid plugin ids", () => {
  for (const args of [
    ["unexpected"], ["--audit"], ["--audit", "HEAD"], ["--audit", "HEAD", "../wrong"],
    ["--audit", "HEAD", "Uppercase"], ["--help", "extra"],
  ]) {
    expect(() => parseProbeArguments(args)).toThrow("Usage");
  }
});

test("the path audit accepts one plugin, its sample, lockfile and generated paths", () => {
  const fixture = "test-data/demo-scaffold.demo";
  expect(unexpectedExtensionPath([
    "plugins/formats/demo/plugin.json", "plugins/formats/demo/native/src/lib.rs",
    fixture, "Cargo.lock", ...Object.values(OUTPUTS),
  ], "demo", [fixture])).toBeUndefined();
});

test("the path audit names shared and other-plugin changes precisely", () => {
  const fixture = "test-data/demo-scaffold/format.marker";
  const paths = [
    "scripts/check-selected-frontend-bundle.ts",
    "crates/prisena-plugin-sdk/src/lib.rs",
    "crates/prisena-format-worker-runtime/src/job.rs",
    "crates/prisena-format-plugin-contract/src/lib.rs",
    "plugins/formats/demo-other/native/src/lib.rs",
    "test-data/demo-scaffold/other-file",
  ];
  for (const path of paths) {
    expect(unexpectedExtensionPath(["plugins/formats/demo/plugin.json", fixture, path], "demo", [fixture]))
      .toBe(path);
  }
});

const priorLock = `
version = 4
[[package]]
name = "prisena-default-worker"
version = "0.1.0"
dependencies = ["existing"]
[[package]]
name = "existing"
version = "0.1.0"
dependencies = ["shared"]
[[package]]
name = "shared"
version = "1.0.0"
`;

const extendedLock = `
version = 4
[[package]]
name = "prisena-default-worker"
version = "0.1.0"
dependencies = ["existing", "prisena-plugin-demo"]
[[package]]
name = "existing"
version = "0.1.0"
dependencies = ["shared 1.0.0"]
[[package]]
name = "prisena-plugin-demo"
version = "0.1.0"
dependencies = ["shared 2.0.0"]
[[package]]
name = "shared"
version = "1.0.0"
[[package]]
name = "shared"
version = "2.0.0"
`;

test("lockfile audit allows Cargo to qualify an existing edge when the addition uses another version", () => {
  expect(() => verifyExtensionLockfile(priorLock, extendedLock, "prisena-plugin-demo")).not.toThrow();
});

test("lockfile audit rejects existing graph edits and unrelated additions", () => {
  expect(() => verifyExtensionLockfile(
    priorLock, extendedLock.replace('"shared 1.0.0"', '"shared 2.0.0"'), "prisena-plugin-demo",
  )).toThrow("Existing locked package or dependencies changed: existing");
  expect(() => verifyExtensionLockfile(
    priorLock, extendedLock + '\n[[package]]\nname = "unrelated"\nversion = "1.0.0"\n', "prisena-plugin-demo",
  )).toThrow("Unrelated locked package added");
  expect(() => verifyExtensionLockfile(
    priorLock, extendedLock.replace("version = 4", "version = 5"), "prisena-plugin-demo",
  )).toThrow("Lockfile metadata changed");
});
