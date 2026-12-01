import { describe, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import {
  developmentSelectionDocument,
  frontendDefines,
  parseBuildSelection,
  pluginDefineName,
  workerFeatures,
  type SelectablePlugin,
} from "../scripts/build-selection";
import { parseArguments as parseWorkerArguments } from "../scripts/build-worker";
import { deriveFrontendProfiles, selectFrontendProfiles } from "../scripts/check-selected-frontend-bundle";
import { PLUGIN_MANIFESTS } from "../src/formats/frontend/manifests.generated";

const CONFIGS = new URL("../build-configs/", import.meta.url);
const configNames = readdirSync(CONFIGS).filter((file) => file.endsWith(".json")).sort();
const declaredPlugins: readonly SelectablePlugin[] = PLUGIN_MANIFESTS;

function config(name: string): Record<string, unknown> {
  return JSON.parse(readFileSync(new URL(name, CONFIGS), "utf8")) as Record<string, unknown>;
}

describe("build selection and the Query test controls", () => {
  test("the default Parquet product ships Query and Generate", () => {
    const raw = config("default.json");
    expect("testControls" in raw).toBe(false);
    expect("remoteSources" in raw).toBe(false);
    const selection = parseBuildSelection(raw, PLUGIN_MANIFESTS);
    expect(selection.plugins).toEqual(["parquet"]);
    expect(selection.testControls).toBe(false);
    expect(selection.developerDetail).toBe(false);
    expect(selection.remoteSources).toBe(false);
    expect(workerFeatures(selection, PLUGIN_MANIFESTS)).toEqual(["generate", "plugin-parquet", "query"]);
  });

  test("each configuration compiles the named declarations and enabled capabilities", () => {
    for (const name of configNames) {
      const selection = parseBuildSelection(config(name), PLUGIN_MANIFESTS);
      const chosen = declaredPlugins.filter((manifest) => selection.plugins.includes(manifest.id));
      const query = selection.query && chosen.some((plugin) => plugin.capabilities.includes("query"));
      const expected = [
        ...chosen.map(({ id }) => `plugin-${id}`),
        ...(query ? ["query"] : []),
        ...(query && selection.testControls ? ["query-test-controls"] : []),
        ...(selection.developerDetail ? ["developer-detail"] : []),
        ...(selection.remoteSources ? ["remote-sources"] : []),
        ...(selection.deltaMemoryCeiling ? ["worker-memory-ceiling"] : []),
        ...(selection.generate.length > 0 ? ["generate"] : []),
      ];
      expect(workerFeatures(selection, PLUGIN_MANIFESTS)).toEqual(expected.sort());
      if (!name.endsWith("-development.json")) expect(selection.testControls).toBe(false);
      expect(selection.deltaMemoryCeiling).toBe(name === "delta-memory-ceiling-development.json");
      const frontend = frontendDefines(selection, PLUGIN_MANIFESTS);
      expect(frontend.__PRISENA_QUERY__).toBe(String(query));
      expect(frontend.__PRISENA_GENERATE__).toBe(String(selection.generate.length > 0));
      for (const plugin of declaredPlugins) {
        expect(frontend[pluginDefineName(plugin.id)]).toBe(String(chosen.includes(plugin)));
      }
    }
    const preview = parseBuildSelection(config("parquet-preview-no-query-development.json"), PLUGIN_MANIFESTS);
    expect(preview.testControls).toBe(true);
    expect(workerFeatures(preview, PLUGIN_MANIFESTS)).not.toContain("query-test-controls");
  });

  test("the Worker memory ceiling is restricted to an explicitly selected local Delta cohort", () => {
    // Delta is paused (ADR-0301), so no current selection can arm the ceiling.
    const trial = { ...config("parquet-development.json"), deltaMemoryCeiling: true };
    expect(() => parseBuildSelection(trial, PLUGIN_MANIFESTS))
      .toThrow("requires a local selection with the Delta plugin");
    expect(() => parseBuildSelection({ ...trial, remoteSources: true }, PLUGIN_MANIFESTS))
      .toThrow("requires a local selection with the Delta plugin");
  });

  test("the Parquet development profile adds diagnostics to the default selection", () => {
    const { testControls, developerDetail, ...selection } = config("parquet-development.json");
    expect(testControls).toBe(true);
    expect(developerDetail).toBe(true);
    expect(selection).toEqual(config("default.json"));
    const parsed = parseBuildSelection(config("parquet-development.json"), PLUGIN_MANIFESTS);
    expect(frontendDefines(parsed, PLUGIN_MANIFESTS))
      .toEqual(frontendDefines(parseBuildSelection(config("default.json"), PLUGIN_MANIFESTS), PLUGIN_MANIFESTS));
  });

  test("the generated all-formats profile follows declarations in Open order", () => {
    const ordered = [...PLUGIN_MANIFESTS].sort((left, right) => left.open.order - right.open.order);
    expect(config("all-formats-development.json"))
      .toEqual({ ...developmentSelectionDocument(ordered.map(({ id }) => id), ordered) });
  });

  test("temporary profiles derive Query and Generate from every selected plugin", () => {
    for (const plugin of declaredPlugins) {
      const selection = developmentSelectionDocument([plugin.id], PLUGIN_MANIFESTS);
      expect(selection.plugins).toEqual([plugin.id]);
      expect(selection.query).toBe(plugin.capabilities.includes("query"));
      expect(selection.generate).toEqual(plugin.capabilities.includes("generate") ? [plugin.id] : []);
      expect(selection.testControls).toBe(true);
      expect(selection.developerDetail).toBe(true);
    }
    const declared = [{ id: "probe", capabilities: ["open"] }, { id: "writer", capabilities: ["open", "generate"] }];
    const only = developmentSelectionDocument(["probe"], declared);
    expect(workerFeatures(only, declared)).toEqual(["developer-detail", "plugin-probe"]);
    const combined = developmentSelectionDocument(["probe", "writer"], declared);
    expect(workerFeatures(combined, declared)).toEqual(["developer-detail", "generate", "plugin-probe", "plugin-writer"]);
    expect(() => developmentSelectionDocument(["probe", "probe"], declared)).toThrow("repeats a plugin identity");
    expect(() => developmentSelectionDocument(["unbound"], declared)).toThrow("unknown plugin unbound");
  });

  test("selects file-backed or temporary Worker builds with one option", () => {
    expect(parseWorkerArguments(["--plugins", "parquet, csv", "--release"]).plugins).toEqual(["parquet", "csv"]);
    expect(parseWorkerArguments(["--config", "a config.json"]).config).toBe("a config.json");
    expect(() => parseWorkerArguments(["--plugins"])).toThrow("requires comma-separated plugin IDs");
    expect(() => parseWorkerArguments(["--plugins", "parquet,"])).toThrow("nonempty plugin IDs");
    expect(() => parseWorkerArguments(["--plugins", "csv", "--config", "default.json"])).toThrow("choose one");
    expect(() => parseWorkerArguments(["--plugins", "csv", "--sidecar"])).toThrow("--sidecar requires the app's shared build configuration");
  });

  test("a selection names declared plugins and their available Generate capabilities", () => {
    const raw = config("default.json");
    expect(() => parseBuildSelection({ ...raw, plugins: ["parquet", "parquet-second"] }, PLUGIN_MANIFESTS))
      .toThrow("unknown plugin parquet-second (no plugins/formats/parquet-second/plugin.json)");
    expect(() => parseBuildSelection({ ...raw, generate: ["parquet", "parquet-second"] }, PLUGIN_MANIFESTS))
      .toThrow("generate names unselected plugin parquet-second");
    const declared = [{ id: "probe", capabilities: ["open"] }];
    expect(() => parseBuildSelection({ ...raw, plugins: ["probe"], generate: ["probe"] }, declared))
      .toThrow("plugin probe declares no generate capability");
  });

  test("testControls is a boolean under its exact key", () => {
    const raw = config("default.json");
    expect(() => parseBuildSelection({ ...raw, testControls: "yes" }, PLUGIN_MANIFESTS))
      .toThrow("testControls must be a boolean");
    expect(() => parseBuildSelection({ ...raw, testControl: true }, PLUGIN_MANIFESTS))
      .toThrow("prisena-build-selection-v2");
  });

  test("remoteSources enables the Worker feature only when explicitly true", () => {
    const raw = config("parquet-development.json");
    const enabled = parseBuildSelection({ ...raw, remoteSources: true }, PLUGIN_MANIFESTS);
    expect(workerFeatures(enabled, PLUGIN_MANIFESTS)).toContain("remote-sources");
    expect(frontendDefines(enabled, PLUGIN_MANIFESTS).__PRISENA_REMOTE_SOURCES__).toBe("true");
    const disabled = parseBuildSelection({ ...raw, remoteSources: false }, PLUGIN_MANIFESTS);
    expect(workerFeatures(disabled, PLUGIN_MANIFESTS)).not.toContain("remote-sources");
    expect(frontendDefines(disabled, PLUGIN_MANIFESTS).__PRISENA_REMOTE_SOURCES__).toBe("false");
    expect(() => parseBuildSelection({ ...raw, remoteSources: 1 }, PLUGIN_MANIFESTS))
      .toThrow("remoteSources must be a boolean");
  });

  test("an S3 browsing Root decodes under the remote selection", () => {
    const check = Bun.spawnSync([process.execPath, "-e", `
      import assert from "node:assert/strict";
      globalThis.__PRISENA_REMOTE_SOURCES__ = true;
      const { decodeWorkspaceRoot } = await import("./src/api/decode.ts");
      const root = {
        kind: "objectStore", rootId: "root-1", displayName: "Oracle", displayPath: "s3://owner/oracle",
        remote: {
          mountId: "mount-1", connectionId: "connection-1", connectionName: "Fixture",
          connectionRevision: "revision-1", transport: "httpCleartext", fileOpen: { kind: "none" },
        },
      };
      assert.equal(decodeWorkspaceRoot(root).remote.fileOpen.kind, "none");
      assert.equal(decodeWorkspaceRoot({
        ...root, remote: { ...root.remote, fileOpen: { kind: "direct" } },
      }).remote.fileOpen.kind, "direct");
      assert.throws(() => decodeWorkspaceRoot({
        ...root, remote: { ...root.remote, fileOpen: { kind: "copy", limitBytes: 1024 } },
      }), /unavailable source/);
    `], { stdout: "pipe", stderr: "pipe" });
    expect(check.exitCode, check.stderr.toString()).toBe(0);
  });

  test("an FTPS Root admits captured copies under the remote selection", () => {
    const check = Bun.spawnSync([process.execPath, "-e", `
      import assert from "node:assert/strict";
      globalThis.__PRISENA_REMOTE_SOURCES__ = true;
      const { decodeWorkspaceRoot } = await import("./src/api/decode.ts");
      const fileOpen = { kind: "copy", limitBytes: 512 * 1024 * 1024 };
      const root = {
        kind: "remoteDirectory", rootId: "root-ftps", displayName: "FTPS fixture", displayPath: "ftps://fixture.test:21/out",
        remote: {
          mountId: "mount-fixture", connectionId: "connection-fixture", connectionName: "Fixture",
          connectionRevision: "revision-fixture", transport: "ftpsPinnedCertificate", fileOpen,
        },
      };
      assert.deepEqual(decodeWorkspaceRoot(root).remote.fileOpen, fileOpen);
      assert.throws(() => decodeWorkspaceRoot({
        ...root, remote: { ...root.remote, fileOpen: { kind: "direct" } },
      }), /unavailable source/);
    `], { stdout: "pipe", stderr: "pipe" });
    expect(check.exitCode, check.stderr.toString()).toBe(0);
  });
});

test("frontend audit covers every file selection and capability-derived solo profiles", async () => {
  const scratch = mkdtempSync(join(tmpdir(), "prisena-frontend-profiles-"));
  try {
    const profiles = await deriveFrontendProfiles(scratch);
    const named = profiles.filter((profile) => profile.configPath?.includes("/build-configs/"))
      .map((profile) => basename(profile.configPath!)).sort();
    expect(named).toEqual(configNames);
    expect(profiles.length).toBeGreaterThanOrEqual(22);
    for (const plugin of declaredPlugins) {
      const soloName = `${plugin.id}-only`;
      const fullName = plugin.capabilities.includes("query") ? `${soloName}-query` : soloName;
      const full = profiles.find(({ name }) => name === fullName);
      expect(full?.plugins).toEqual([plugin.id]);
      expect(full?.query).toBe(plugin.capabilities.includes("query"));
      expect(full?.generate).toEqual(plugin.capabilities.includes("generate") ? [plugin.id] : []);
      if (full?.query || full?.generate.length) {
        const preview = profiles.find(({ name }) => name === `${soloName}-no-query`);
        expect(preview?.plugins).toEqual([plugin.id]);
        expect(preview?.query).toBe(false);
        expect(preview?.generate).toEqual([]);
      }
    }
    expect(profiles.filter((profile) => profile.configPath === undefined)
      .map(({ profiling }) => profiling === true)).toEqual([false, true]);
    expect(selectFrontendProfiles(profiles, "orc-only").map(({ query }) => query)).toEqual([false]);
    expect(selectFrontendProfiles(profiles, "orc-only-query").map(({ query }) => query)).toEqual([true]);
    expect(selectFrontendProfiles(profiles, "csv-only").map(({ query }) => query)).toEqual([true]);
    expect(selectFrontendProfiles(profiles, "parquet-preview-no-query").map(({ query }) => query)).toEqual([false]);
    expect(selectFrontendProfiles(profiles, "csv-development").map(({ name }) => name)).toEqual(["config/csv-development"]);

    const namedConfigs = join(scratch, "configs");
    mkdirSync(namedConfigs);
    writeFileSync(join(namedConfigs, "default.json"), JSON.stringify(config("default.json")));
    writeFileSync(join(namedConfigs, "csv-only-query.json"), JSON.stringify({
      ...developmentSelectionDocument(["csv"], declaredPlugins), query: false,
    }));
    const namespaced = await deriveFrontendProfiles(scratch, namedConfigs);
    expect(selectFrontendProfiles(namespaced, "csv-only-query").map(({ query }) => query)).toEqual([true]);
    expect(selectFrontendProfiles(namespaced, "config/csv-only-query").map(({ query }) => query)).toEqual([false]);
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
});
