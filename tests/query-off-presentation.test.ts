import { describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { frontendDefines } from "../scripts/build-selection";
import { PLUGIN_MANIFESTS } from "../src/formats/frontend/manifests.generated";

const fixture = fileURLToPath(new URL("./fixtures/query-off-presentation.tsx", import.meta.url));
const repositoryRoot = dirname(dirname(fileURLToPath(import.meta.url)));

describe("Query-off presentation", () => {
  test("renders the Parquet selection without advertising omitted public Query", async () => {
    const outputDirectory = await mkdtemp(join(tmpdir(), "prisena-query-off-presentation-"));
    try {
      // The default selection's plugin with Query and Generate compiled out.
      const define = {
        ...frontendDefines({ plugins: ["parquet"], query: false, generate: [] }, PLUGIN_MANIFESTS),
      };
      const build = await Bun.build({
        entrypoints: [fixture], target: "bun", outdir: outputDirectory, define,
      });
      expect(build.success, build.logs.map(String).join("\n")).toBe(true);
      const result = Bun.spawnSync([process.execPath, join(outputDirectory, "query-off-presentation.js")], {
        cwd: repositoryRoot, stdout: "pipe", stderr: "pipe",
      });
      expect(result.exitCode, new TextDecoder().decode(result.stderr)).toBe(0);
    } finally {
      await rm(outputDirectory, { recursive: true, force: true });
    }
  }, 30_000);
});
