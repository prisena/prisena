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
import { COMPLETE_PLUGIN_SOURCE_CATALOG, FORMAT_PLUGIN_SOURCE_CATALOG } from "../src-tauri/resources/format-plugins/formatPluginStartup.generated";

const repositoryRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const unselectedFormatRoot = /^src\/(?:api\/(?:iceberg|delta|hudi)(?:Decode|BrowserFixtures)\.ts|formats\/frontend\/(?:iceberg|delta|hudi)[A-Za-z0-9]*\.ts|components\/(?:iceberg|delta|hudi)\/)/;
const nonParquetFormatRoot = /^src\/(?:api\/(?:paimon|iceberg|delta|hudi)(?:Decode|BrowserFixtures)\.ts|formats\/frontend\/(?:orc|avro|csv|paimon|iceberg|delta|hudi)[A-Za-z0-9]*\.ts|components\/(?:orc|avro|csv|paimon|iceberg|delta|hudi)\/)/;
const nonOrcFormatRoot = /^src\/(?:api\/(?:paimon|iceberg|delta|hudi)(?:Decode|BrowserFixtures)\.ts|formats\/frontend\/(?:parquet|avro|csv|paimon|iceberg|delta|hudi)[A-Za-z0-9]*\.ts|components\/(?:avro|csv|paimon|iceberg|delta|hudi)\/|components\/parquet\/(?!ByteSampleView\.tsx))/;
const nonAvroFormatRoot = /^src\/(?:api\/(?:paimon|iceberg|delta|hudi)(?:Decode|BrowserFixtures)\.ts|formats\/frontend\/(?:parquet|orc|csv|paimon|iceberg|delta|hudi)[A-Za-z0-9]*\.ts|components\/(?:orc|csv|paimon|iceberg|delta|hudi)\/|components\/parquet\/(?!ByteSampleView\.tsx))/;
const nonCsvFormatRoot = /^src\/(?:api\/(?:paimon|iceberg|delta|hudi)(?:Decode|BrowserFixtures)\.ts|formats\/frontend\/(?:parquet|orc|avro|paimon|iceberg|delta|hudi)[A-Za-z0-9]*\.ts|components\/(?:orc|avro|paimon|iceberg|delta|hudi)\/|components\/parquet\/(?!ByteSampleView\.tsx))/;
const nonIcebergFormatRoot = /^src\/(?:api\/(?:paimon|delta|hudi)(?:Decode|BrowserFixtures)\.ts|formats\/frontend\/(?:csv|paimon|delta|hudi)[A-Za-z0-9]*\.ts|components\/(?:csv|paimon|delta|hudi)\/)/;
const nonDeltaFormatRoot = /^src\/(?:api\/(?:paimon|iceberg|hudi)(?:Decode|BrowserFixtures)\.ts|formats\/frontend\/(?:csv|paimon|iceberg|hudi)[A-Za-z0-9]*\.ts|components\/(?:csv|paimon|iceberg|hudi)\/)/;
const nonHudiFormatRoot = /^src\/(?:api\/(?:paimon|iceberg|delta)(?:Decode|BrowserFixtures)\.ts|formats\/frontend\/(?:csv|paimon|iceberg|delta)[A-Za-z0-9]*\.ts|components\/(?:csv|paimon|iceberg|delta)\/)/;
// Step 4 still composes these Parquet helpers through shared Workbench code.
// Keep the allowance exact: the ORC profile must not acquire the standalone
// Parquet module, generator, or any additional Parquet implementation source.
const orcSharedParquetTransition = new Set([
  "src/components/parquet/quickLookParquet.ts",
  "src/components/parquet/parquetModel.ts",
  "src/components/parquet/ParquetDetailInspector.tsx",
  "src/components/parquet/ParquetPageViews.tsx",
  "src/formats/frontend/parquetBreadcrumbs.ts",
  "src/formats/frontend/parquetActions.ts",
  "src/formats/frontend/parquetSessionIO.ts",
]);
const avroSharedParquetTransition = new Set([
  "src/components/parquet/quickLookParquet.ts",
  "src/components/parquet/parquetModel.ts",
  "src/components/parquet/ParquetDetailInspector.tsx",
  "src/components/parquet/ParquetPageViews.tsx",
  "src/formats/frontend/parquetBreadcrumbs.ts",
  "src/formats/frontend/parquetActions.ts",
  "src/formats/frontend/parquetSessionIO.ts",
]);
const csvSharedParquetTransition = new Set(avroSharedParquetTransition);

const standaloneAvroSources = Object.freeze([
  "src/formats/frontend/avro.ts",
  "src/formats/frontend/avroNavigation.ts",
  "src/formats/frontend/avroOutline.ts",
  "src/formats/frontend/avroBreadcrumbs.ts",
  "src/formats/frontend/avroSessionIO.ts",
  "src/components/avro/AvroFileRouteView.tsx",
]);
const icebergPrivateAvroFrontendSources = new Set([
  "src/formats/frontend/avroBreadcrumbs.ts",
]);
const standaloneCsvSources = Object.freeze([
  "src/formats/frontend/csv.ts",
  "src/formats/frontend/csvNavigation.ts",
  "src/formats/frontend/csvOutline.ts",
  "src/formats/frontend/csvBreadcrumbs.ts",
  "src/formats/frontend/csvSessionIO.ts",
  "src/components/csv/CsvFileRouteView.tsx",
]);

interface Profile {
  name: string;
  plugins?: readonly string[];
  configPath?: string;
  format: "parquet" | "orc" | "avro" | "csv" | "iceberg" | "delta" | "hudi" | "paimon";
  query: boolean;
  generate: boolean;
}

const sourceFormatIds = FORMAT_PLUGIN_SOURCE_CATALOG.map(({ formatId }) => formatId);
const sourceGenerateIds = FORMAT_PLUGIN_SOURCE_CATALOG
  .filter(({ generateFeature }) => generateFeature !== null)
  .map(({ formatId }) => formatId);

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

async function inspectProfile(profile: Profile, outputRoot: string): Promise<void> {
  const rendered = new Map<string, number>();
  const initial = new Set<string>();
  const provenanceOnly = new Set<string>();
  let checkedConfig = false;
  const auditPlugin: Plugin = {
    name: "prisena-selected-frontend-module-audit",
    configResolved(config) {
      for (const format of sourceFormatIds) {
        const suffix = format.toUpperCase().replaceAll("-", "_");
        assert.equal(config.define[`__PRISENA_FORMAT_${suffix}__`], String(format === profile.format), `${profile.name}: ${format} standalone selection`);
      }
      assert.equal(config.define.__PRISENA_QUERY__, String(profile.query), `${profile.name}: public Query selection`);
      for (const format of sourceGenerateIds) {
        const suffix = format.toUpperCase().replaceAll("-", "_");
        assert.equal(config.define[`__PRISENA_GENERATE_${suffix}__`], String(profile.generate && format === profile.format), `${profile.name}: ${format} Generate selection`);
      }
      const selectedPlugins = profile.plugins ?? (profile.format === "parquet" ? ["parquet"] : []);
      for (const plugin of COMPLETE_PLUGIN_SOURCE_CATALOG) {
        const suffix = plugin.pluginId.toUpperCase().replaceAll("-", "_");
        assert.equal(config.define[`__PRISENA_PLUGIN_SELECTED_${suffix}__`], String(selectedPlugins.includes(plugin.pluginId)), `${profile.name}: ${plugin.pluginId} selection`);
      }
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
            // Shared Run evidence may retain the pinned provenance identifier.
            // Permit only that literal, never a Paimon decoder or other code.
            if (source === "src/api/paimonDecode.ts"
              && /^const PAIMON_DEPENDENCY_REVISION = "[a-f0-9]{40}";$/.test(module.code?.trim() ?? "")) {
              provenanceOnly.add(source);
            }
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
  const excludedRoots = profile.format === "parquet"
    ? nonParquetFormatRoot
    : profile.format === "orc"
      ? nonOrcFormatRoot
      : profile.format === "avro"
        ? nonAvroFormatRoot
        : profile.format === "csv"
          ? nonCsvFormatRoot
          : profile.format === "iceberg"
            ? nonIcebergFormatRoot
            : profile.format === "delta"
              ? nonDeltaFormatRoot
              : profile.format === "hudi"
                ? nonHudiFormatRoot
                : unselectedFormatRoot;
  const unwanted = [...rendered]
    .filter(([source, bytes]) => (
      bytes > 0
      && excludedRoots.test(source)
      && !provenanceOnly.has(source)
      && !(profile.format === "orc" && orcSharedParquetTransition.has(source))
      && !(profile.format === "avro" && avroSharedParquetTransition.has(source))
      && !(profile.format === "csv" && csvSharedParquetTransition.has(source))
    ))
    .map(([source, bytes]) => `${source} (${bytes} bytes)`);
  assert.deepEqual(unwanted, [], `${profile.name}: unselected format code entered the bundle`);
  if (profile.format === "parquet") {
    assert.equal(rendered.get("src/formats/frontend/legacySessionIO.ts") ?? 0, 0,
      `${profile.name}: legacy Workspace Session I/O entered a complete Parquet bundle`);
  }

  const plugins = profile.plugins ?? (profile.format === "parquet" ? ["parquet"] : []);
  for (const [source, bytes] of rendered) {
    const catalogOwner = source.match(/^src\/i18n\/plugins\/([^/.]+)(?:\/|\.)/)?.[1];
    if (catalogOwner && bytes > 0) assert(plugins.includes(catalogOwner),
      `${profile.name}: unselected plugin message catalog was rendered: ${source}`);
  }
  const requiredSources = profile.format === "parquet"
    ? [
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
      ]
    : profile.format === "orc"
      ? [
          "src/formats/frontend/orc.ts",
          "src/formats/frontend/orcSessionIO.ts",
          "src/formats/frontend/orcOutline.ts",
          "src/components/orc/OrcFileRouteView.tsx",
          "src/components/orc/OrcStructureViews.tsx",
        ]
      : profile.format === "avro"
        ? [
            ...standaloneAvroSources,
            "src/components/avro/AvroStructureViews.tsx",
            "src/components/avro/quickLookAvro.ts",
          ]
      : profile.format === "csv"
        ? [
            ...standaloneCsvSources,
            "src/components/csv/CsvStructureViews.tsx",
            "src/components/csv/quickLookCsv.ts",
          ]
      : profile.format === "iceberg"
        ? [
            "src/formats/frontend/iceberg.ts",
            "src/formats/frontend/icebergNavigation.ts",
            "src/formats/frontend/icebergOutline.ts",
            "src/formats/frontend/icebergBreadcrumbs.ts",
            "src/formats/frontend/icebergSessionIO.ts",
            "src/api/icebergDecode.ts",
            "src/components/iceberg/IcebergFileRouteView.tsx",
            "src/components/iceberg/IcebergStructureViews.tsx",
            "src/components/parquet/ParquetAccountPages.tsx",
            "src/components/orc/OrcStructureViews.tsx",
            "src/components/avro/AvroStructureViews.tsx",
          ]
      : profile.format === "delta"
        ? [
            "src/formats/frontend/delta.ts",
            "src/formats/frontend/deltaData.ts",
            "src/formats/frontend/deltaNavigation.ts",
            "src/formats/frontend/deltaOutline.ts",
            "src/formats/frontend/deltaBreadcrumbs.ts",
            "src/formats/frontend/deltaSessionIO.ts",
            "src/formats/frontend/deltaAccess.ts",
            "src/components/delta/DeltaFileRouteView.tsx",
            "src/api/deltaDecode.ts",
            "src/components/delta/DeltaStructureViews.tsx",
            "src/components/parquet/ParquetAccountPages.tsx",
          ]
      : profile.format === "hudi"
        ? [
            "src/formats/frontend/hudi.ts",
            "src/formats/frontend/hudiData.ts",
            "src/formats/frontend/hudiNavigation.ts",
            "src/formats/frontend/hudiOutline.ts",
            "src/formats/frontend/hudiBreadcrumbs.ts",
            "src/formats/frontend/hudiSessionIO.ts",
            "src/formats/frontend/hudiAccess.ts",
            "src/api/hudiDecode.ts",
            "src/components/hudi/HudiFileRouteView.tsx",
            "src/components/hudi/HudiStructureViews.tsx",
            "src/components/parquet/ParquetAccountPages.tsx",
          ]
      : [
          "src/formats/frontend/paimon.ts",
          "src/formats/frontend/paimonNavigation.ts",
          "src/formats/frontend/paimonOutline.ts",
          "src/formats/frontend/paimonBreadcrumbs.ts",
          "src/formats/frontend/paimonSessionIO.ts",
          "src/api/paimonDecode.ts",
          "src/components/paimon/PaimonFileRouteView.tsx",
          "src/components/paimon/PaimonStructureViews.tsx",
          // Paimon child formats remain usable without standalone ORC/Avro Open.
          "src/components/orc/OrcStructureViews.tsx",
          "src/components/avro/AvroStructureViews.tsx",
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
  if (profile.format === "parquet" && !plugins.includes("parquet")) {
    // Independent plugins share no module, state or renderer with the default.
    for (const source of ["src/formats/frontend/parquet.ts", "src/formats/frontend/parquetCapabilities.tsx",
      "src/components/parquet/ParquetStructureViews.tsx"]) {
      assert.equal(rendered.get(source) ?? 0, 0,
        `${profile.name}: default Parquet ${source} entered an independent plugin bundle`);
    }
  }
  for (const plugin of COMPLETE_PLUGIN_SOURCE_CATALOG) {
    const manifest = JSON.parse(readFileSync(join(repositoryRoot,
      "plugins/formats", plugin.pluginId, "plugin.json"), "utf8")) as {
        id: string;
        frontendCapabilities: { entry: string };
      };
    assert.equal(manifest.id, plugin.pluginId, `${profile.name}: plugin source identity`);
    assert.equal((rendered.get(manifest.frontendCapabilities.entry) ?? 0) > 0,
      plugins.includes(plugin.pluginId), `${profile.name}: ${plugin.pluginId} unique contribution closure`);
  }
  for (const source of sourceFormatIds
    .filter((format) => format !== profile.format)
    .map((format) => `src/formats/frontend/${format}.ts`)) {
    assert.equal(rendered.get(source) ?? 0, 0, `${profile.name}: unselected standalone ${source} was rendered`);
  }
  if (profile.format !== "avro") {
    for (const source of standaloneAvroSources) {
      if (profile.format === "iceberg" && icebergPrivateAvroFrontendSources.has(source)) {
        continue;
      }
      assert.equal(
        rendered.get(source) ?? 0,
        0,
        `${profile.name}: unselected standalone Avro source ${source} was rendered`,
      );
    }
  }
  if (profile.format !== "csv") {
    for (const source of standaloneCsvSources) {
      assert.equal(
        rendered.get(source) ?? 0,
        0,
        `${profile.name}: unselected standalone CSV source ${source} was rendered`,
      );
    }
  }
  if (profile.format !== "parquet") {
    assert.equal(
      rendered.get("src/formats/generator/parquet.ts") ?? 0,
      0,
      `${profile.name}: unselected Parquet Generator contribution was rendered`,
    );
  }
  const avroGeneratorSource = "src/formats/generator/avro.ts";
  if (profile.format === "avro" && profile.generate) {
    assert(
      (rendered.get(avroGeneratorSource) ?? 0) > 0,
      `${profile.name}: selected Avro Generator contribution was removed`,
    );
  } else {
    assert.equal(
      rendered.get(avroGeneratorSource) ?? 0,
      0,
      `${profile.name}: unselected Avro Generator contribution was rendered`,
    );
  }
  const csvGeneratorSource = "src/formats/generator/csv.ts";
  if (profile.format === "csv" && profile.generate) {
    assert(
      (rendered.get(csvGeneratorSource) ?? 0) > 0,
      `${profile.name}: selected CSV Generator contribution was removed`,
    );
  } else {
    assert.equal(
      rendered.get(csvGeneratorSource) ?? 0,
      0,
      `${profile.name}: unselected CSV Generator contribution was rendered`,
    );
  }
  const icebergGeneratorSource = "src/formats/generator/iceberg.ts";
  const parquetOptionsSource = "src/formats/generator/parquetOptions.ts";
  if (profile.format === "iceberg" && profile.generate) {
    assert(
      (rendered.get(icebergGeneratorSource) ?? 0) > 0,
      `${profile.name}: selected Iceberg Generator contribution was removed`,
    );
    assert(
      (rendered.get(parquetOptionsSource) ?? 0) > 0,
      `${profile.name}: Iceberg private Parquet options were removed`,
    );
  } else {
    assert.equal(
      rendered.get(icebergGeneratorSource) ?? 0,
      0,
      `${profile.name}: unselected Iceberg Generator contribution was rendered`,
    );
  }
  const deltaGeneratorSource = "src/formats/generator/delta.ts";
  if (profile.format === "delta" && profile.generate) {
    assert(
      (rendered.get(deltaGeneratorSource) ?? 0) > 0,
      `${profile.name}: selected Delta Generator contribution was removed`,
    );
    assert(
      (rendered.get(parquetOptionsSource) ?? 0) > 0,
      `${profile.name}: Delta private Parquet options were removed`,
    );
  } else {
    assert.equal(
      rendered.get(deltaGeneratorSource) ?? 0,
      0,
      `${profile.name}: unselected Delta Generator contribution was rendered`,
    );
  }

  const paimonGeneratorSource = "src/formats/generator/paimon.ts";
  if (profile.format === "paimon" && profile.generate) {
    assert(
      (rendered.get(paimonGeneratorSource) ?? 0) > 0,
      `${profile.name}: selected Paimon Generator contribution was removed`,
    );
  } else {
    assert.equal(
      rendered.get(paimonGeneratorSource) ?? 0,
      0,
      `${profile.name}: unselected Paimon Generator contribution was rendered`,
    );
  }

  const generatorSource = "src/api/generatorBrowserFixtures.ts";
  if (profile.generate) {
    assert((rendered.get(generatorSource) ?? 0) > 0, `${profile.name}: selected Generate fixture was removed`);
  } else {
    assert.equal(rendered.get(generatorSource) ?? 0, 0, `${profile.name}: disabled Generate fixture was rendered`);
  }
  process.stdout.write(`${profile.name}: ${rendered.size} source modules checked; unselected format roots absent\n`);
}

async function main(): Promise<void> {
  const originalCwd = process.cwd();
  process.chdir(repositoryRoot);
  const outputRoot = await mkdtemp(join(tmpdir(), "prisena-selected-frontend-"));
  try {
    const generateConfig = join(outputRoot, "paimon-generate.json");
    const orcConfig = join(outputRoot, "orc-inspect.json");
    const avroConfig = join(outputRoot, "avro-inspect.json");
    const avroGenerateConfig = join(outputRoot, "avro-generate.json");
    const csvConfig = join(outputRoot, "csv-inspect.json");
    const csvGenerateConfig = join(outputRoot, "csv-generate.json");
    const icebergConfig = join(outputRoot, "iceberg-inspect.json");
    const icebergGenerateConfig = join(outputRoot, "iceberg-generate.json");
    const deltaConfig = join(outputRoot, "delta-inspect.json");
    const hudiConfig = join(outputRoot, "hudi-inspect.json");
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
    for (const [path, format] of [[deltaConfig, "delta"], [hudiConfig, "hudi"]]) {
      await writeFile(path, JSON.stringify({
        schemaVersion: "prisena-build-selection-v1", formats: [format], query: true, generate: [],
      }));
    }
    const deltaGenerateConfig = join(outputRoot, "delta-generate.json");
    await writeFile(generateConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v1",
      formats: ["paimon"],
      query: false,
      generate: ["paimon"],
    }));
    await writeFile(orcConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v1",
      formats: ["orc"],
      query: true,
      generate: [],
    }));
    await writeFile(avroConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v1",
      formats: ["avro"],
      query: true,
      generate: [],
    }));
    await writeFile(avroGenerateConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v1",
      formats: ["avro"],
      query: false,
      generate: ["avro"],
    }));
    await writeFile(csvConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v1",
      formats: ["csv"],
      query: true,
      generate: [],
    }));
    await writeFile(csvGenerateConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v1",
      formats: ["csv"],
      query: false,
      generate: ["csv"],
    }));
    await writeFile(icebergConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v1",
      formats: ["iceberg"],
      query: true,
      generate: [],
    }));
    await writeFile(icebergGenerateConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v1",
      formats: ["iceberg"],
      query: false,
      generate: ["iceberg"],
    }));
    await writeFile(deltaGenerateConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v1",
      formats: ["delta"],
      query: false,
      generate: ["delta"],
    }));
    const profiles: Profile[] = [
      { name: "parquet-open-only", configPath: basicConfig, format: "parquet", plugins: ["parquet-basic"], query: false, generate: false },
      { name: "parquet-two-plugins", configPath: join(repositoryRoot, "build-configs/parquet-plugins-development.json"), format: "parquet", plugins: ["parquet", "parquet-basic"], query: true, generate: true },
      { name: "parquet-verifier-only", configPath: verifierConfig, format: "parquet", plugins: ["parquet-verifier"], query: true, generate: false },
      { name: "parquet-auditor-only", configPath: auditorConfig, format: "parquet", plugins: ["parquet-auditor"], query: true, generate: true },
      { name: "parquet-auditor-pair", configPath: join(repositoryRoot, "build-configs/parquet-auditor-development.json"), format: "parquet", plugins: ["parquet", "parquet-auditor"], query: true, generate: true },
      { name: "parquet-verifier-pair", configPath: join(repositoryRoot, "build-configs/parquet-verifier-development.json"), format: "parquet", plugins: ["parquet", "parquet-verifier"], query: true, generate: true },
      { name: "parquet-preview-no-query", configPath: join(repositoryRoot, "build-configs/parquet-preview-no-query-development.json"), format: "parquet", plugins: ["parquet"], query: false, generate: false },
      { name: "delta-inspect", configPath: deltaConfig, format: "delta", query: true, generate: false },
      { name: "hudi-inspect", configPath: hudiConfig, format: "hudi", query: true, generate: false },
      {
        name: "default-parquet",
        format: "parquet",
        query: true,
        generate: true,
      },
      {
        name: "orc-inspect",
        configPath: orcConfig,
        format: "orc",
        query: true,
        generate: false,
      },
      {
        name: "avro-inspect",
        configPath: avroConfig,
        format: "avro",
        query: true,
        generate: false,
      },
      {
        name: "avro-generate",
        configPath: avroGenerateConfig,
        format: "avro",
        query: false,
        generate: true,
      },
      {
        name: "csv-inspect",
        configPath: csvConfig,
        format: "csv",
        query: true,
        generate: false,
      },
      {
        name: "csv-generate",
        configPath: csvGenerateConfig,
        format: "csv",
        query: false,
        generate: true,
      },
      {
        name: "iceberg-inspect",
        configPath: icebergConfig,
        format: "iceberg",
        query: true,
        generate: false,
      },
      {
        name: "iceberg-generate",
        configPath: icebergGenerateConfig,
        format: "iceberg",
        query: false,
        generate: true,
      },
      {
        name: "delta-generate",
        configPath: deltaGenerateConfig,
        format: "delta",
        query: false,
        generate: true,
      },
      {
        name: "paimon-inspect-only",
        configPath: join(repositoryRoot, "build-configs/paimon-inspect-only.json"),
        format: "paimon",
        query: false,
        generate: false,
      },
      {
        name: "paimon-generate-only",
        configPath: generateConfig,
        format: "paimon",
        query: false,
        generate: true,
      },
    ];
    const extensionConfigPath = process.env.PRISENA_EXTENSION_PROBE_CONFIG;
    if (extensionConfigPath) {
      const extension = JSON.parse(readFileSync(extensionConfigPath, "utf8")) as {
        plugins: string[]; query: boolean; generate: string[];
      };
      profiles.unshift({ name: "extension-probe", configPath: extensionConfigPath,
        format: "parquet", plugins: extension.plugins, query: extension.query,
        generate: extension.generate.includes("parquet") });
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
