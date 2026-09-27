/**
 * Verify build-time frontend selection against Rollup's rendered module graph.
 * Run with `bun run scripts/check-selected-frontend-bundle.ts`.
 *
 * A source import or a catalog string is not evidence that code was emitted.
 * `renderedLength` is the byte count Rollup actually retained from each module
 * before minification. Each profile builds to an owned temporary directory.
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { build, type Plugin } from "vite";
import { pluginDefineName } from "./build-selection";
import { PLUGIN_MANIFESTS } from "../src/formats/frontend/manifests.generated";

const repositoryRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
interface Profile {
  name: string;
  plugins?: readonly string[];
  configPath?: string;
  query: boolean;
  generate: boolean;
}

function sourceModule(path: string): string | null {
  const sourcePath = relative(repositoryRoot, path).split(sep).join("/");
  return sourcePath.startsWith("src/") ? sourcePath : null;
}

/** Heavy views the Workbench fetches after its first paint (P07). */
const deferredPresentationSources = [
  "src/components/plan/PlanPane.tsx",
  "src/components/plan/PlanComparePane.tsx",
  "src/components/plan/MetricProfileView.tsx",
  "src/components/plan/PlanMapView.tsx",
  "src/components/generator/GenerationTabPage.tsx",
];

/** The generic Inspection Document presentation, owned by no plugin. */
const documentPathSources = [
  "src/formats/frontend/documentPlugin.ts",
  "src/components/document/DocumentFileView.tsx",
  "src/components/document/DocumentRenderer.tsx",
];

async function inspectProfile(profile: Profile, outputRoot: string): Promise<void> {
  const rendered = new Map<string, number>();
  const initial = new Set<string>();
  let checkedConfig = false;
  const auditPlugin: Plugin = {
    name: "prisena-selected-frontend-module-audit",
    configResolved(config) {
      assert.equal(config.define.__PRISENA_QUERY__, String(profile.query), `${profile.name}: public Query selection`);
      assert.equal(config.define.__PRISENA_GENERATE__, String(profile.generate), `${profile.name}: Generate selection`);
      const selectedPlugins = profile.plugins ?? ["parquet"];
      for (const manifest of PLUGIN_MANIFESTS) {
        assert.equal(config.define[pluginDefineName(manifest.id)], String(selectedPlugins.includes(manifest.id)),
          `${profile.name}: ${manifest.id} selection`);
      }
      // The retired per-format selection constants must not return.
      assert(!Object.keys(config.define).some((key) => key.startsWith("__PRISENA_FORMAT_")
        || (key.startsWith("__PRISENA_GENERATE_") && key !== "__PRISENA_GENERATE__")),
      `${profile.name}: retired per-format constants were defined`);
      checkedConfig = true;
    },
    generateBundle(_options, bundle) {
      for (const artifact of Object.values(bundle)) {
        if (artifact.type !== "chunk") continue;
        for (const [path, module] of Object.entries(artifact.modules)) {
          const source = sourceModule(path);
          if (source !== null) {
            rendered.set(source, (rendered.get(source) ?? 0) + module.renderedLength);
            if (artifact.isEntry && module.renderedLength > 0) initial.add(source);
          }
        }
      }
    },
  };

  const previousConfig = process.env.PRISENA_BUILD_CONFIG;
  if (profile.configPath === undefined) delete process.env.PRISENA_BUILD_CONFIG;
  else process.env.PRISENA_BUILD_CONFIG = profile.configPath;
  try {
    await build({
      root: repositoryRoot,
      configFile: join(repositoryRoot, "vite.config.ts"),
      // Repeated builds from a worktree may share a symlinked node_modules;
      // the bundle loader's temporary config path can vanish between profiles.
      configLoader: "runner",
      logLevel: "error",
      plugins: [auditPlugin],
      build: {
        outDir: join(outputRoot, profile.name),
        emptyOutDir: true,
        reportCompressedSize: false,
      },
    });
  } finally {
    if (previousConfig === undefined) delete process.env.PRISENA_BUILD_CONFIG;
    else process.env.PRISENA_BUILD_CONFIG = previousConfig;
  }

  assert(checkedConfig, `${profile.name}: Vite did not resolve the selected build configuration`);
  assert(rendered.size > 0, `${profile.name}: Rollup rendered no source modules`);
  const plugins = profile.plugins ?? ["parquet"];
  for (const [source, bytes] of rendered) {
    const catalogOwner = source.match(/^src\/i18n\/plugins\/([^/.]+)(?:\/|\.)/)?.[1];
    if (catalogOwner && bytes > 0) assert(plugins.includes(catalogOwner),
      `${profile.name}: unselected plugin message catalog was rendered: ${source}`);
  }
  const requiredSources = [
    ...(plugins.includes("parquet")
      ? ["src/formats/frontend/parquet.ts", "src/components/parquet/ParquetStructureViews.tsx"] : []),
    ...(plugins.includes("parquet-basic")
      ? ["src/formats/frontend/parquetBasic.ts",
        "src/components/parquet-basic/ParquetBasicOpenLoadingStatus.tsx"] : []),
    ...(plugins.includes("parquet-auditor")
      ? ["src/formats/frontend/parquetAuditor.tsx", "src/i18n/plugins/parquet-auditor.ts"] : []),
    ...(plugins.includes("parquet-verifier")
      ? ["src/formats/frontend/parquetVerifier.tsx"] : []),
    ...(profile.generate ? ["src/formats/generator/parquet.ts"] : []),
  ];
  for (const source of requiredSources) {
    assert((rendered.get(source) ?? 0) > 0, `${profile.name}: required ${source} was removed`);
  }
  for (const source of deferredPresentationSources) {
    assert(!initial.has(source), `${profile.name}: deferred ${source} entered the initial chunk`);
  }
  if (profile.query) {
    assert((rendered.get("src/components/plan/PlanPane.tsx") ?? 0) > 0,
      `${profile.name}: the deferred Plan view was not emitted`);
  }
  if (profile.generate) {
    assert((rendered.get("src/components/generator/GenerationTabPage.tsx") ?? 0) > 0,
      `${profile.name}: the deferred Generate view was not emitted`);
  }
  if (!plugins.includes("parquet")) {
    // Independent plugins share no module, state or renderer with the default.
    for (const source of ["src/formats/frontend/parquet.ts", "src/formats/frontend/parquetCapabilities.tsx",
      "src/components/parquet/ParquetStructureViews.tsx"]) {
      assert.equal(rendered.get(source) ?? 0, 0,
        `${profile.name}: default Parquet ${source} entered an independent plugin bundle`);
    }
  }
  // A frontend-less plugin compiles no frontend source of its own to audit.
  for (const manifest of PLUGIN_MANIFESTS) {
    if (manifest.frontendCapabilities === null) continue;
    assert.equal((rendered.get(manifest.frontendCapabilities.entry) ?? 0) > 0,
      plugins.includes(manifest.id), `${profile.name}: ${manifest.id} unique contribution closure`);
  }
  // Frontend-less plugins are presented by the generic Inspection Document
  // path (ADR-0155 P5): it is emitted exactly when one of them is selected.
  const documentPluginSelected = PLUGIN_MANIFESTS.some((manifest) => (
    manifest.frontendCapabilities === null && plugins.includes(manifest.id)
  ));
  for (const source of documentPathSources) {
    assert.equal((rendered.get(source) ?? 0) > 0, documentPluginSelected,
      `${profile.name}: generic Inspection Document ${source} ${documentPluginSelected ? "was removed" : "entered a bundle without a document plugin"}`);
  }
  const generatorSource = "src/api/generatorBrowserFixtures.ts";
  if (profile.generate) {
    assert((rendered.get(generatorSource) ?? 0) > 0, `${profile.name}: selected Generate fixture was removed`);
  } else {
    assert.equal(rendered.get(generatorSource) ?? 0, 0, `${profile.name}: disabled Generate fixture was rendered`);
  }
  process.stdout.write(`${profile.name}: ${rendered.size} source modules checked; unselected plugin roots absent\n`);
}

async function main(): Promise<void> {
  const originalCwd = process.cwd();
  process.chdir(repositoryRoot);
  const outputRoot = await mkdtemp(join(tmpdir(), "prisena-selected-frontend-"));
  try {
    const basicConfig = join(outputRoot, "parquet-open-only.json");
    const verifierConfig = join(outputRoot, "parquet-verifier-only.json");
    const auditorConfig = join(outputRoot, "parquet-auditor-only.json");
    await writeFile(auditorConfig, JSON.stringify({ schemaVersion: "prisena-build-selection-v2", plugins: ["parquet-auditor"], formats: [], query: true, generate: ["parquet-auditor"] }));
    await writeFile(basicConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v2", plugins: ["parquet-basic"], formats: [], query: true, generate: [],
    }));
    await writeFile(verifierConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v2", plugins: ["parquet-verifier"], formats: [], query: true, generate: [],
    }));
    const profiles: Profile[] = [
      { name: "parquet-open-only", configPath: basicConfig, plugins: ["parquet-basic"], query: false, generate: false },
      { name: "parquet-two-plugins", configPath: join(repositoryRoot, "build-configs/parquet-plugins-development.json"), plugins: ["parquet", "parquet-basic"], query: true, generate: true },
      { name: "parquet-verifier-only", configPath: verifierConfig, plugins: ["parquet-verifier"], query: true, generate: false },
      { name: "parquet-auditor-only", configPath: auditorConfig, plugins: ["parquet-auditor"], query: true, generate: true },
      { name: "parquet-auditor-pair", configPath: join(repositoryRoot, "build-configs/parquet-auditor-development.json"), plugins: ["parquet", "parquet-auditor"], query: true, generate: true },
      { name: "parquet-verifier-pair", configPath: join(repositoryRoot, "build-configs/parquet-verifier-development.json"), plugins: ["parquet", "parquet-verifier"], query: true, generate: true },
      { name: "parquet-preview-no-query", configPath: join(repositoryRoot, "build-configs/parquet-preview-no-query-development.json"), plugins: ["parquet"], query: false, generate: false },
      { name: "csv-development", configPath: join(repositoryRoot, "build-configs/csv-development.json"), plugins: ["parquet", "csv"], query: true, generate: true },
      { name: "default-parquet", query: true, generate: true },
    ];
    const extensionConfigPath = process.env.PRISENA_EXTENSION_PROBE_CONFIG;
    if (extensionConfigPath) {
      const extension = JSON.parse(readFileSync(extensionConfigPath, "utf8")) as {
        plugins: string[]; query: boolean; generate: string[];
      };
      const probePlugins = PLUGIN_MANIFESTS.filter((manifest) => extension.plugins.includes(manifest.id));
      profiles.unshift({ name: "extension-probe", configPath: extensionConfigPath,
        plugins: extension.plugins,
        query: extension.query && probePlugins.some((manifest) => (manifest.capabilities as readonly string[]).includes("query")),
        generate: extension.generate.length > 0 });
    }
    const failures: Error[] = [];
    const requestedProfile = process.env.PRISENA_FRONTEND_AUDIT_PROFILE;
    const selectedProfiles = requestedProfile ? profiles.filter(profile => profile.name === requestedProfile) : profiles;
    assert(selectedProfiles.length > 0, "Unknown frontend audit profile");
    for (const profile of selectedProfiles) {
      try {
        await inspectProfile(profile, outputRoot);
      } catch (error) {
        failures.push(error instanceof Error ? error : new Error(String(error)));
      }
    }
    if (failures.length > 0) {
      for (const failure of failures) process.stderr.write(`${failure.message}\n`);
      throw new Error(`${failures.length} selected frontend bundle profile(s) failed`);
    }
  } finally {
    await rm(outputRoot, { recursive: true, force: true });
    process.chdir(originalCwd);
  }
}

await main();
