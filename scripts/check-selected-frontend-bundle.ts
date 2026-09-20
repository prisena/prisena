/**
 * Verify build-time frontend selection against Rollup's rendered module graph.
 * Run with `bun run scripts/check-selected-frontend-bundle.ts`.
 *
 * A source import or a catalog string is not evidence that code was emitted.
 * `renderedLength` is the byte count Rollup actually retained from each module
 * before minification. Both profiles build to an owned temporary directory.
 */
import assert from "node:assert/strict";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { build, type Plugin } from "vite";

const repositoryRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const unselectedFormatRoot = /^src\/(?:api\/(?:iceberg|delta|hudi)(?:Decode|BrowserFixtures)\.ts|formats\/frontend\/(?:iceberg|delta|hudi)\.ts|components\/(?:iceberg|delta|hudi)\/)/;

interface Profile {
  name: string;
  configPath: string;
  generatePaimon: boolean;
}

function sourceModule(path: string): string | null {
  const sourcePath = relative(repositoryRoot, path).split(sep).join("/");
  return sourcePath.startsWith("src/") ? sourcePath : null;
}

async function inspectProfile(profile: Profile, outputRoot: string): Promise<void> {
  const rendered = new Map<string, number>();
  let checkedConfig = false;
  const auditPlugin: Plugin = {
    name: "prisena-selected-frontend-module-audit",
    configResolved(config) {
      assert.equal(config.define.__PRISENA_FORMAT_PAIMON__, "true", `${profile.name}: Paimon selection`);
      for (const format of ["ICEBERG", "DELTA", "HUDI", "ORC", "AVRO", "CSV", "PARQUET"]) {
        assert.equal(config.define[`__PRISENA_FORMAT_${format}__`], "false", `${profile.name}: ${format} standalone selection`);
      }
      assert.equal(config.define.__PRISENA_QUERY__, "false", `${profile.name}: public Query selection`);
      assert.equal(config.define.__PRISENA_GENERATE_PAIMON__, String(profile.generatePaimon), `${profile.name}: Paimon Generate selection`);
      for (const format of ["AVRO", "CSV", "DELTA", "ICEBERG", "PARQUET"]) {
        assert.equal(config.define[`__PRISENA_GENERATE_${format}__`], "false", `${profile.name}: ${format} Generate selection`);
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
          }
        }
      }
    },
  };

  const previousConfig = process.env.PRISENA_BUILD_CONFIG;
  process.env.PRISENA_BUILD_CONFIG = profile.configPath;
  try {
    await build({
      root: repositoryRoot,
      configFile: join(repositoryRoot, "vite.config.ts"),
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
  const unwanted = [...rendered]
    .filter(([source, bytes]) => bytes > 0 && unselectedFormatRoot.test(source))
    .map(([source, bytes]) => `${source} (${bytes} bytes)`);
  assert.deepEqual(unwanted, [], `${profile.name}: unselected format code entered the bundle`);

  for (const source of [
    "src/formats/frontend/paimon.ts",
    "src/api/paimonDecode.ts",
    "src/components/paimon/PaimonStructureViews.tsx",
    // Paimon child formats remain usable without standalone ORC/Avro Open.
    "src/components/orc/OrcStructureViews.tsx",
    "src/components/avro/AvroStructureViews.tsx",
  ]) {
    assert((rendered.get(source) ?? 0) > 0, `${profile.name}: required ${source} was removed`);
  }
  for (const source of [
    "src/formats/frontend/orc.ts",
    "src/formats/frontend/avro.ts",
  ]) {
    assert.equal(rendered.get(source) ?? 0, 0, `${profile.name}: unselected standalone ${source} was rendered`);
  }

  const generatorSource = "src/api/generatorBrowserFixtures.ts";
  if (profile.generatePaimon) {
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
    await writeFile(generateConfig, JSON.stringify({
      schemaVersion: "prisena-build-selection-v1",
      formats: ["paimon"],
      query: false,
      generate: ["paimon"],
    }));
    const profiles: Profile[] = [
      {
        name: "paimon-inspect-only",
        configPath: join(repositoryRoot, "build-configs/paimon-inspect-only.json"),
        generatePaimon: false,
      },
      {
        name: "paimon-generate-only",
        configPath: generateConfig,
        generatePaimon: true,
      },
    ];
    const failures: Error[] = [];
    for (const profile of profiles) {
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
