import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { parseManifest } from "../scripts/format-plugins";

test("DuckDB declares leased local Preview and schema-qualified Query without a writer", () => {
  const manifest = parseManifest(JSON.parse(readFileSync(new URL("../plugins/formats/duckdb/plugin.json", import.meta.url), "utf8")) as unknown);
  expect(manifest.native.fileReadLease).toEqual({
    mode: "sharedOfdWholeFile", maximumSourceBytes: 17179869184,
    absentSuffixes: [".wal", ".wal.checkpoint", ".wal.recovery"],
  });
  expect(manifest.sources).toEqual(["localFile"]);
  expect(manifest.targetShape).toBe("file");
  expect(manifest.frontend).toBeNull();
  expect(manifest.capabilities).toEqual(["open", "metadataPreview", "dataPreview", "query"]);
  expect(manifest.queryTableLayout).toBe("schemaQualified");
  expect(manifest.functionClasses).toEqual({
    "duckdb.catalog": "retainedProjection",
    "duckdb.open": "open",
    "duckdb.preview": "liveRead",
    "duckdb.query": "engineExecution",
    "duckdb.recognize": "control",
  });
  expect(manifest.generator).toBeNull();
  const generated = readFileSync(new URL("../plugins/formats/duckdb/native/src/declaration.generated.rs", import.meta.url), "utf8");
  expect(generated).toContain("local_file_read_lease: Some(DeclaredFileReadLease");
  expect(generated).toContain("LocalFileReadLeaseModeV1::SharedOfdWholeFile");
  expect(generated).toContain("source_authorities: &[OperationAuthorityKindV1::LocalFileRead]");
  expect(generated).toContain("query_table_layout: QueryTableLayoutV1::SchemaQualified");
  expect(generated).toContain("fn query(");
  expect(generated).toContain("fn preview(");
  expect(generated).not.toContain("fn generate(");
});
