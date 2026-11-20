import { expect, test } from "bun:test";

import { OUTPUTS } from "../scripts/format-plugins";
import { parseProbeArguments, unexpectedExtensionPath } from "../scripts/extension-probe";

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
