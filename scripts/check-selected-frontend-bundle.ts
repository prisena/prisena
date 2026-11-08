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
import { checkBuildOutput, recordingsUnder, type Recording } from "./check-dist-assets";
import { loadManifests } from "./format-plugins";
import { PLUGIN_MANIFESTS } from "../src/formats/frontend/manifests.generated";

const repositoryRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const sourceManifests = loadManifests(repositoryRoot);
interface Profile {
  name: string;
  plugins?: readonly string[];
  configPath?: string;
  query: boolean;
  generate: boolean;
  profiling?: boolean;
}

/** A repository source the bundle may hold: the application's, or a plugin directory's. */
function sourceModule(path: string): string | null {
  const sourcePath = relative(repositoryRoot, path).split(sep).join("/");
  return sourcePath.startsWith("src/") || sourcePath.startsWith("plugins/formats/") ? sourcePath : null;
}

/** The plugin whose directory holds a source. */
function pluginDirectoryOwner(source: string): string | null {
  return source.match(/^plugins\/formats\/([^/]+)\//)?.[1] ?? null;
}

/** Heavy views the Workbench fetches after its first paint (P07). */
const deferredPresentationSources = [
  "src/components/plan/PlanPane.tsx",
  "src/components/plan/PlanComparePane.tsx",
  "src/components/run/profile/RunProfileView.tsx",
  "src/components/plan/PlanMapView.tsx",
  "src/components/generator/GenerationTabPage.tsx",
];

/** The one Inspection Document presentation, owned by no plugin and used by all. */
const documentPathSources = [
  "src/formats/frontend/documentPlugin.ts",
  "src/components/document/DocumentFileView.tsx",
  "src/components/document/DocumentRenderer.tsx",
];

async function inspectProfile(profile: Profile, outputRoot: string, recordings: readonly Recording[]): Promise<void> {
  const rendered = new Map<string, number>();
  const initial = new Set<string>();
  const renderers = new Set<string>();
  let checkedConfig = false;
  const auditPlugin: Plugin = {
    name: "prisena-selected-frontend-module-audit",
    configResolved(config) {
      assert.equal(config.define.__PRISENA_QUERY__, String(profile.query), `${profile.name}: public Query selection`);
      assert.equal(config.define.__PRISENA_GENERATE__, String(profile.generate), `${profile.name}: Generate selection`);
      // Only Vite's dev server serves the Browser Mock's recordings.
      assert.equal(config.define.__PRISENA_BROWSER_MOCK__, "false", `${profile.name}: Browser Mock recordings in a build`);
      // Only the dev server shows the development performance line.
      assert.equal(config.define.__PRISENA_DIAGNOSTICS__, "false", `${profile.name}: development diagnostics in a build`);
      assert.equal(config.define.__PRISENA_HDFS_READER_ACCEPTANCE__, "false", `${profile.name}: Reader acceptance UI in an ordinary build`);
      assert.equal(config.define.__PRISENA_REACT_PROFILING__, String(profile.profiling === true), `${profile.name}: explicit React build flavor`);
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
        assert(!/(HdfsReaderAcceptancePanel|hdfsReaderAcceptance|hdfsReaderSettlement)/.test(artifact.fileName),
          `${profile.name}: Reader acceptance chunk in ordinary bundle: ${artifact.fileName}`);
        for (const [path, module] of Object.entries(artifact.modules)) {
          if (module.renderedLength > 0 && /react-dom\/cjs\/react-dom-(client\.production|profiling\.profiling)\.js$/.test(path)) renderers.add(path.split("/").pop()!);
          const source = sourceModule(path);
          if (source !== null) {
            if (module.renderedLength > 0) {
              assert(!/src\/(diagnostics\/(HdfsReaderAcceptancePanel|hdfsReaderAcceptance|hdfsReaderSettlement)\.|i18n\/hdfsReaderAcceptance\.en\.)/.test(source),
                `${profile.name}: Reader acceptance control/copy in ordinary bundle: ${source}`);
            }
            rendered.set(source, (rendered.get(source) ?? 0) + module.renderedLength);
            if (artifact.isEntry && module.renderedLength > 0) initial.add(source);
          }
        }
      }
    },
  };

  const previousConfig = process.env.PRISENA_BUILD_CONFIG;
  const previousProfiling = process.env.PRISENA_REACT_PROFILING;
  const previousReaderAcceptance = process.env.PRISENA_HDFS_READER_ACCEPTANCE;
  process.env.PRISENA_HDFS_READER_ACCEPTANCE = "0";
  process.env.PRISENA_REACT_PROFILING = profile.profiling ? "1" : "0";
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
    if (previousReaderAcceptance === undefined) delete process.env.PRISENA_HDFS_READER_ACCEPTANCE;
    else process.env.PRISENA_HDFS_READER_ACCEPTANCE = previousReaderAcceptance;
    if (previousProfiling === undefined) delete process.env.PRISENA_REACT_PROFILING;
    else process.env.PRISENA_REACT_PROFILING = previousProfiling;
    if (previousConfig === undefined) delete process.env.PRISENA_BUILD_CONFIG;
    else process.env.PRISENA_BUILD_CONFIG = previousConfig;
  }

  assert(renderers.has(profile.profiling ? "react-dom-profiling.profiling.js" : "react-dom-client.production.js"), `${profile.name}: correct production renderer was not emitted`);
  assert.equal(renderers.size,1,`${profile.name}: mixed renderers`);
  assert(checkedConfig, `${profile.name}: Vite did not resolve the selected build configuration`);
  checkBuildOutput(join(outputRoot, profile.name), recordings);
  assert(rendered.size > 0, `${profile.name}: Rollup rendered no source modules`);
  const plugins = profile.plugins ?? ["parquet"];
  for (const [source, bytes] of rendered) {
    // Nothing of an unselected plugin's directory, its message catalog
    // included, enters a bundle.
    const owner = pluginDirectoryOwner(source);
    if (owner && bytes > 0) assert(plugins.includes(owner),
      `${profile.name}: unselected plugin ${owner}'s ${source} was rendered`);
    // The development performance line and what feeds it are removed.
    assert(!source.startsWith("src/diagnostics/") || bytes === 0,
      `${profile.name}: development diagnostics ${source} was rendered`);
  }
  const requiredSources = [
    ...(plugins.includes("parquet")
      ? ["plugins/formats/parquet/frontend/parquet.ts", "plugins/formats/parquet/frontend/parquetQuickLook.tsx"] : []),
    ...(profile.generate ? ["plugins/formats/parquet/generator/parquet.ts"] : []),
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
    // A build without the default plugin carries none of its renderers, nor
    // the Quick Look picture only its renderer draws.
    for (const source of ["plugins/formats/parquet/frontend/parquet.ts",
      "plugins/formats/parquet/frontend/parquetQuickLook.tsx",
      "plugins/formats/parquet/frontend/quicklook/QuickLookCard.tsx"]) {
      assert.equal(rendered.get(source) ?? 0, 0,
        `${profile.name}: default Parquet ${source} entered a bundle without the parquet plugin`);
    }
  }
  // A plugin's frontend module is emitted exactly when the plugin is selected.
  for (const manifest of PLUGIN_MANIFESTS) {
    if (manifest.frontend === null) continue;
    assert.equal((rendered.get(manifest.frontend.entry) ?? 0) > 0,
      plugins.includes(manifest.id), `${profile.name}: ${manifest.id} unique frontend module closure`);
  }
  // A document-only plugin still contributes its selected Open labels. Its
  // catalog must enter exactly its own selected bundles, just like a renderer.
  for (const manifest of sourceManifests) {
    if (manifest.messages === null) continue;
    assert.equal((rendered.get(manifest.messages.entry) ?? 0) > 0,
      plugins.includes(manifest.id), `${profile.name}: ${manifest.id} message catalog selection`);
  }
  // Every plugin is presented through its Inspection Document (ADR-0155
  // decision 5), so the one Document presentation is in every bundle.
  for (const source of documentPathSources) {
    assert((rendered.get(source) ?? 0) > 0, `${profile.name}: Inspection Document ${source} was removed`);
  }
  const generatorSource = "src/api/generatorBrowserFixtures.ts";
  if (profile.generate) {
    assert((rendered.get(generatorSource) ?? 0) > 0, `${profile.name}: selected Generate fixture was removed`);
  } else {
    assert.equal(rendered.get(generatorSource) ?? 0, 0, `${profile.name}: disabled Generate fixture was rendered`);
  }
  process.stdout.write(`${profile.name}: ${rendered.size} source modules checked; unselected plugin roots, Browser Mock recordings and development diagnostics absent\n`);
}

async function main(): Promise<void> {
  const originalCwd = process.cwd();
  process.chdir(repositoryRoot);
  const outputRoot = await mkdtemp(join(tmpdir(), "prisena-selected-frontend-"));
  try {
    // A document plugin alone: the default Parquet frontend and Generate leave the bundle.
    const csvOnlyConfig = join(outputRoot, "csv-only.json");
    await writeFile(csvOnlyConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v2", plugins: ["csv"], formats: [], query: true, generate: [],
    }));
    const orcOnlyConfig = join(outputRoot, "orc-only.json");
    await writeFile(orcOnlyConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v2", plugins: ["orc"], formats: [], query: false, generate: [],
    }));
    const avroOnlyConfig = join(outputRoot, "avro-only.json");
    await writeFile(avroOnlyConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v2", plugins: ["avro"], formats: [], query: true, generate: [],
    }));
    const deltaOnlyConfig = join(outputRoot, "delta-only.json");
    await writeFile(deltaOnlyConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v2", plugins: ["delta"], formats: [], query: false, generate: [],
    }));
    const icebergOnlyConfig = join(outputRoot, "iceberg-only.json");
    await writeFile(icebergOnlyConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v2", plugins: ["iceberg"], formats: [], query: false, generate: [],
    }));
    const hudiOnlyConfig = join(outputRoot, "hudi-only.json");
    await writeFile(hudiOnlyConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v2", plugins: ["hudi"], formats: [], query: false, generate: [],
    }));
    const paimonOnlyQueryConfig = join(outputRoot, "paimon-only-query.json");
    await writeFile(paimonOnlyQueryConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v2", plugins: ["paimon"], formats: [], query: true, generate: [],
    }));
    const paimonOnlyNoQueryConfig = join(outputRoot, "paimon-only-no-query.json");
    await writeFile(paimonOnlyNoQueryConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v2", plugins: ["paimon"], formats: [], query: false, generate: [],
    }));
    const duckdbOnlyConfig = join(outputRoot, "duckdb-only.json");
    await writeFile(duckdbOnlyConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v2", plugins: ["duckdb"], formats: [], query: false, generate: [],
    }));
    const profiles: Profile[] = [
      { name: "paimon-only-query", configPath: paimonOnlyQueryConfig, plugins: ["paimon"], query: true, generate: false },
      { name: "paimon-only-no-query", configPath: paimonOnlyNoQueryConfig, plugins: ["paimon"], query: false, generate: false },
      { name: "paimon-development", configPath: join(repositoryRoot, "build-configs/paimon-development.json"), plugins: ["parquet", "paimon"], query: true, generate: true },
      { name: "duckdb-only", configPath: duckdbOnlyConfig, plugins: ["duckdb"], query: false, generate: false },
      { name: "duckdb-development", configPath: join(repositoryRoot, "build-configs/duckdb-development.json"), plugins: ["parquet", "duckdb"], query: true, generate: true },
      { name: "hudi-only", configPath: hudiOnlyConfig, plugins: ["hudi"], query: false, generate: false },
      { name: "hudi-development", configPath: join(repositoryRoot, "build-configs/hudi-development.json"), plugins: ["parquet", "hudi"], query: true, generate: true },
      { name: "iceberg-only", configPath: icebergOnlyConfig, plugins: ["iceberg"], query: false, generate: false },
      { name: "iceberg-development", configPath: join(repositoryRoot, "build-configs/iceberg-development.json"), plugins: ["parquet", "iceberg"], query: true, generate: true },
      { name: "delta-only", configPath: deltaOnlyConfig, plugins: ["delta"], query: false, generate: false },
      { name: "delta-development", configPath: join(repositoryRoot, "build-configs/delta-development.json"), plugins: ["parquet", "delta"], query: true, generate: true },
      { name: "avro-only", configPath: avroOnlyConfig, plugins: ["avro"], query: true, generate: false },
      { name: "avro-development", configPath: join(repositoryRoot, "build-configs/avro-development.json"), plugins: ["parquet", "avro"], query: true, generate: true },
      { name: "format-development", configPath: join(repositoryRoot, "build-configs/format-development.json"), plugins: ["parquet", "orc", "avro"], query: true, generate: true },
      { name: "orc-only", configPath: orcOnlyConfig, plugins: ["orc"], query: false, generate: false },
      { name: "orc-development", configPath: join(repositoryRoot, "build-configs/orc-development.json"), plugins: ["parquet", "orc"], query: true, generate: true },
      { name: "csv-only", configPath: csvOnlyConfig, plugins: ["csv"], query: true, generate: false },
      { name: "parquet-development", configPath: join(repositoryRoot, "build-configs/parquet-development.json"), plugins: ["parquet"], query: true, generate: true },
      { name: "parquet-preview-no-query", configPath: join(repositoryRoot, "build-configs/parquet-preview-no-query-development.json"), plugins: ["parquet"], query: false, generate: false },
      { name: "csv-development", configPath: join(repositoryRoot, "build-configs/csv-development.json"), plugins: ["parquet", "csv"], query: true, generate: true },
      { name: "default-parquet", query: true, generate: true },
      { name: "default-parquet-profiling", query: true, generate: true, profiling: true },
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
    const recordings = recordingsUnder();
    for (const profile of selectedProfiles) {
      try {
        await inspectProfile(profile, outputRoot, recordings);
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
