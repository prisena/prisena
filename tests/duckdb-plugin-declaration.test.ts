import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { parseManifest } from "../scripts/format-plugins";

test("DuckDB alone opts into the exact standalone source lease and metadata-only surface", () => {
  const manifest = parseManifest(JSON.parse(readFileSync(new URL("../plugins/formats/duckdb/plugin.json", import.meta.url), "utf8")) as unknown);
  expect(manifest.native.fileReadLease).toEqual({
    mode: "sharedOfdWholeFile", maximumSourceBytes: 17179869184,
    absentSuffixes: [".wal", ".wal.checkpoint", ".wal.recovery"],
  });
  expect(manifest.sources).toEqual(["localFile"]);
  expect(manifest.targetShape).toBe("file");
  expect(manifest.frontend).toBeNull();
  expect(manifest.capabilities).toEqual(["open", "metadataPreview"]);
  const generated = readFileSync(new URL("../plugins/formats/duckdb/native/src/declaration.generated.rs", import.meta.url), "utf8");
  expect(generated).toContain("local_file_read_lease: Some(DeclaredFileReadLease");
  expect(generated).toContain("LocalFileReadLeaseModeV1::SharedOfdWholeFile");
  expect(generated).not.toContain("fn query(");
  expect(generated).not.toContain("fn preview(");
});
