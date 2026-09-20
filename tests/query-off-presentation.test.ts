import { describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const fixture = fileURLToPath(new URL("./fixtures/query-off-presentation.tsx", import.meta.url));
const repositoryRoot = dirname(dirname(fileURLToPath(import.meta.url)));

describe("Query-off presentation", () => {
  test("renders reduced and full format selections without advertising omitted public Query", async () => {
    const outputDirectory = await mkdtemp(join(tmpdir(), "prisena-query-off-presentation-"));
    try {
      for (const [profile, includeSiblingFormats] of [
        ["paimon-only", false], ["all-formats", true],
      ] as const) {
        const define = Object.fromEntries(
          ["PARQUET", "ORC", "AVRO", "CSV", "ICEBERG", "DELTA", "HUDI"]
            .map((format) => [`__PRISENA_FORMAT_${format}__`, String(includeSiblingFormats)]),
        );
        define.__PRISENA_FORMAT_PAIMON__ = "true";
        define.__PRISENA_QUERY__ = "false";
        for (const format of ["PARQUET", "AVRO", "CSV", "PAIMON", "ICEBERG", "DELTA"]) {
          define[`__PRISENA_GENERATE_${format}__`] = "false";
        }
        const outdir = join(outputDirectory, profile);
        const build = await Bun.build({
          entrypoints: [fixture], target: "bun", outdir, define,
        });
        expect(build.success, `${profile}: ${build.logs.map(String).join("\n")}`).toBe(true);
        const result = Bun.spawnSync([process.execPath, join(outdir, "query-off-presentation.js")], {
          cwd: repositoryRoot, stdout: "pipe", stderr: "pipe",
        });
        expect(result.exitCode, `${profile}: ${new TextDecoder().decode(result.stderr)}`).toBe(0);
      }
    } finally {
      await rm(outputDirectory, { recursive: true, force: true });
    }
  }, 30_000);
});
