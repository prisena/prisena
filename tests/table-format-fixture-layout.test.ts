import { describe, expect, test } from "bun:test";
import { existsSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dir, "..");

function fixture(path: string): string {
  const absolute = join(root, path);
  expect(existsSync(absolute)).toBe(true);
  expect(statSync(absolute).size).toBeGreaterThan(0);
  return absolute;
}

describe("table-format fixture ownership", () => {
  test("keeps complete Delta tables under root test-data", () => {
    fixture(
      "test-data/delta/table-with-dv-small/part-00000-fae5310a-a37d-4e51-827b-c3d5516560ca-c000.snappy.parquet",
    );
    fixture(
      "test-data/delta/table-with-dv-small/deletion_vector_61d16c75-6994-46b7-a15b-8b538852e50e.bin",
    );
    fixture(
      "test-data/delta/simple_table_with_checkpoint/_delta_log/00000000000000000010.checkpoint.parquet",
    );
    fixture(
      "test-data/delta/simple_table_with_cdc/_change_data/cdc-00000-a846ce80-2eec-484d-bef7-0e63557786ca.c000.snappy.parquet",
    );

    const ignore = readFileSync(join(root, ".gitignore"), "utf8");
    expect(ignore).toContain("!/test-data/delta/**/*.parquet");
    expect(ignore).toContain("!/test-data/delta/**/*.bin");
    expect(
      existsSync(join(root, "spikes/delta-integration/historical-df54/fixtures")),
    ).toBe(false);
  });

  test("owns Hudi archives and Iceberg inputs only under root test-data", () => {
    const hudiArchives = [
      "table_log_compaction",
      "table_log_only",
      "v6_nonpartitioned",
      "v6_nonpartitioned_rollback",
      "v6_trips_8i1u",
      "v6_trips_8i3d",
      "v8_nonpartitioned",
      "v9_txns_nonpart_nometa",
    ];
    for (const name of hudiArchives) {
      const bytes = readFileSync(fixture(`test-data/hudi/${name}.zip.fixture`));
      expect(bytes.subarray(0, 2).toString()).toBe("PK");
    }
    fixture("test-data/iceberg/metadata-only/v2.metadata.json");
    fixture("test-data/iceberg/metadata-only/v3.metadata.json");

    expect(existsSync(join(root, "crates/prisena-hudi/test-data"))).toBe(false);
    expect(existsSync(join(root, "spikes/iceberg-integration/fixtures"))).toBe(false);
  });

  test("provides one executable materializer without tracking path-bound output", () => {
    const script = fixture("test-data/materialize-table-fixtures.sh");
    expect(statSync(script).mode & 0o111).not.toBe(0);
    const source = readFileSync(script, "utf8");
    expect(source).toContain("materialize_hudi");
    expect(source).toContain("materialize_iceberg");
    expect(source).toContain("--example generate_silo_fixture");
    expect(source).toContain("spikes/iceberg-independent-observer/run-gate.sh");

    expect(readFileSync(join(root, "test-data/hudi/.gitignore"), "utf8")).toContain(
      "/materialized/",
    );
    expect(
      readFileSync(join(root, "test-data/iceberg/.gitignore"), "utf8"),
    ).toContain("/materialized/");
  });
});
