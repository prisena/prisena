/**
 * Verify build-time frontend selection against Rollup's rendered module graph.
 * Run with `bun run scripts/check-selected-frontend-bundle.ts`.
 *
 * A source import or a catalog string is not evidence that code was emitted.
 * `renderedLength` is the byte count Rollup actually retained from each module
 * before minification. Each profile builds to an owned temporary directory.
 */
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { build, type Plugin } from "vite";
import { developmentSelectionDocument, parseBuildSelection, pluginDefineName, type BuildSelectionDocument } from "./build-selection";
import { checkBuildOutput, recordingsUnder, type Recording } from "./check-dist-assets";
import { loadManifests } from "./format-plugins";

const repositoryRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const sourceManifests = loadManifests(repositoryRoot);
// These selectors predate the derived profiles and keep their Query-off coverage.
const legacyPreviewSelectors = new Set(["delta-only", "duckdb-only", "hudi-only", "iceberg-only", "orc-only"]);
interface Profile {
  name: string;
  plugins: readonly string[];
  configPath?: string;
  query: boolean;
  generate: readonly string[];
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
      const defines = config.define;
      assert(defines, `${profile.name}: Vite did not supply build defines`);
      assert.equal(defines.__PRISENA_QUERY__, String(profile.query), `${profile.name}: public Query selection`);
      assert.equal(defines.__PRISENA_GENERATE__, String(profile.generate.length > 0), `${profile.name}: Generate selection`);
      // Only Vite's dev server serves the Browser Mock's recordings.
      assert.equal(defines.__PRISENA_BROWSER_MOCK__, "false", `${profile.name}: Browser Mock recordings in a build`);
      // Only the dev server shows the development performance line.
      assert.equal(defines.__PRISENA_DIAGNOSTICS__, "false", `${profile.name}: development diagnostics in a build`);
      assert.equal(defines.__PRISENA_REACT_PROFILING__, String(profile.profiling === true), `${profile.name}: explicit React build flavor`);
      for (const manifest of sourceManifests) {
        assert.equal(defines[pluginDefineName(manifest.id)], String(profile.plugins.includes(manifest.id)),
          `${profile.name}: ${manifest.id} selection`);
      }
      // The retired per-format selection constants must not return.
      assert(!Object.keys(defines).some((key) => key.startsWith("__PRISENA_FORMAT_")
        || (key.startsWith("__PRISENA_GENERATE_") && key !== "__PRISENA_GENERATE__")),
      `${profile.name}: retired per-format constants were defined`);
      checkedConfig = true;
    },
    generateBundle(_options, bundle) {
      for (const artifact of Object.values(bundle)) {
        if (artifact.type !== "chunk") continue;
        for (const [path, module] of Object.entries(artifact.modules)) {
          if (module.renderedLength > 0 && /react-dom\/cjs\/react-dom-(client\.production|profiling\.profiling)\.js$/.test(path)) renderers.add(path.split("/").pop()!);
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
  const previousProfiling = process.env.PRISENA_REACT_PROFILING;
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
  const { plugins } = profile;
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
  if (plugins.includes("parquet")) {
    assert((rendered.get("plugins/formats/parquet/frontend/parquetQuickLook.tsx") ?? 0) > 0,
      `${profile.name}: Parquet Quick Look was removed`);
  }
  for (const source of deferredPresentationSources) {
    assert(!initial.has(source), `${profile.name}: deferred ${source} entered the initial chunk`);
  }
  if (profile.query) {
    assert((rendered.get("src/components/plan/PlanPane.tsx") ?? 0) > 0,
      `${profile.name}: the deferred Plan view was not emitted`);
  }
  if (profile.generate.length > 0) {
    assert((rendered.get("src/components/generator/GenerationTabPage.tsx") ?? 0) > 0,
      `${profile.name}: the deferred Generate view was not emitted`);
  }
  // A plugin's frontend module is emitted exactly when the plugin is selected.
  for (const manifest of sourceManifests) {
    if (manifest.frontend === null) continue;
    assert.equal((rendered.get(manifest.frontend.entry) ?? 0) > 0,
      plugins.includes(manifest.id), `${profile.name}: ${manifest.id} unique frontend module closure`);
  }
  for (const manifest of sourceManifests) {
    if (manifest.generator === null || !profile.generate.includes(manifest.id)) continue;
    assert((rendered.get(manifest.generator.entry) ?? 0) > 0,
      `${profile.name}: selected ${manifest.id} Generator was removed`);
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
  if (profile.generate.length > 0) {
    assert((rendered.get(generatorSource) ?? 0) > 0, `${profile.name}: selected Generate fixture was removed`);
  } else {
    assert.equal(rendered.get(generatorSource) ?? 0, 0, `${profile.name}: disabled Generate fixture was rendered`);
  }
  process.stdout.write(`${profile.name}: ${rendered.size} source modules checked; unselected plugin roots, Browser Mock recordings and development diagnostics absent\n`);
}

function profileFor(name: string, document: unknown, configPath?: string): Profile {
  const selection = parseBuildSelection(document, sourceManifests);
  const query = selection.query && sourceManifests.some((plugin) =>
    selection.plugins.includes(plugin.id) && plugin.capabilities.includes("query"));
  return { name, plugins: selection.plugins, query, generate: selection.generate, configPath };
}

/** Check each named configuration and both capability modes of each plugin. */
export async function deriveFrontendProfiles(outputRoot: string, configRoot = join(repositoryRoot, "build-configs")): Promise<Profile[]> {
  const profiles = readdirSync(configRoot).filter((name) => name.endsWith(".json")).sort().map((file) => {
    const configPath = join(configRoot, file);
    return profileFor(`config/${file.slice(0, -".json".length)}`, JSON.parse(readFileSync(configPath, "utf8")), configPath);
  });
  const defaults = profiles.find((profile) => profile.name === "config/default");
  assert(defaults, "Missing default frontend build configuration");
  const fallback = { ...defaults, name: `default-${defaults.plugins.join("-")}`, configPath: undefined };
  profiles.push(fallback, { ...fallback, name: `${fallback.name}-profiling`, profiling: true });

  async function addProfile(name: string, selection: BuildSelectionDocument): Promise<void> {
    const configPath = join(outputRoot, `${name}.json`);
    await writeFile(configPath, JSON.stringify(selection));
    profiles.push(profileFor(name, selection, configPath));
  }
  for (const plugin of sourceManifests) {
    const name = `${plugin.id}-only`;
    const development = developmentSelectionDocument([plugin.id], sourceManifests);
    const selection = { ...development, testControls: false, developerDetail: false };
    await addProfile(selection.query ? `${name}-query` : name, selection);
    if (selection.query || selection.generate.length > 0) {
      // Exercise the same plugin with only its Open and Preview capabilities.
      await addProfile(`${name}-no-query`, { ...selection, query: false, generate: [] });
    }
  }
  return profiles;
}

export function selectFrontendProfiles(profiles: Profile[], requested?: string): Profile[] {
  if (requested === undefined || requested === "") return profiles;
  const name = legacyPreviewSelectors.has(requested) ? `${requested}-no-query` : requested;
  const exact = profiles.filter((profile) => profile.name === name);
  if (exact.length > 0) return exact;
  const solo = name.endsWith("-only") ? profiles.find((profile) => profile.name === `${name}-query`) : undefined;
  if (solo) return [solo];
  const configured = profiles.find((profile) => profile.name === `config/${name}`);
  if (configured) return [configured];
  return profiles.filter((profile) => name.endsWith("-no-query") && profile.name === `config/${name}-development`);
}

async function main(): Promise<void> {
  const originalCwd = process.cwd();
  process.chdir(repositoryRoot);
  const outputRoot = await mkdtemp(join(tmpdir(), "prisena-selected-frontend-"));
  try {
    const profiles = await deriveFrontendProfiles(outputRoot);
    const extensionConfigPath = process.env.PRISENA_EXTENSION_PROBE_CONFIG;
    if (extensionConfigPath) {
      const extension = JSON.parse(readFileSync(extensionConfigPath, "utf8"));
      profiles.unshift(profileFor("extension-probe", extension, extensionConfigPath));
    }
    const failures: Error[] = [];
    const selectedProfiles = selectFrontendProfiles(profiles, process.env.PRISENA_FRONTEND_AUDIT_PROFILE);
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

if (import.meta.main) await main();
