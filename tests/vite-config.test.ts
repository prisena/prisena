import { realpathSync } from "node:fs";
import { describe, expect, test } from "bun:test";
import viteConfig from "../vite.config";

describe("Vite development boundary", () => {
  test("uses the Parquet product selection for ordinary frontend builds and previews", () => {
    expect(viteConfig.define?.__PRISENA_FORMAT_PARQUET__).toBe("true");
    expect(viteConfig.define?.__PRISENA_QUERY__).toBe("true");
    expect(viteConfig.define?.__PRISENA_GENERATE_PARQUET__).toBe("true");
    for (const format of ["ORC", "AVRO", "CSV", "PAIMON", "ICEBERG", "DELTA", "HUDI"]) {
      expect(viteConfig.define?.[`__PRISENA_FORMAT_${format}__`]).toBe("false");
    }
    for (const format of ["AVRO", "CSV", "PAIMON", "ICEBERG", "DELTA"]) {
      expect(viteConfig.define?.[`__PRISENA_GENERATE_${format}__`]).toBe("false");
    }
  });

  test("admits the exact shared dependency root used by a linked worktree", () => {
    const dependencyRoot = realpathSync(new URL("../node_modules", import.meta.url));

    expect(viteConfig.server?.fs?.allow).toContain(dependencyRoot);
    expect(viteConfig.server?.fs?.allow).toHaveLength(2);
  });
});
