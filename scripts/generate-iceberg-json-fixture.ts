import { mkdir, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";

// Original synthetic declarations, not an official-reader fixture or row oracle.
// Fixed identifiers and times keep every output byte deterministic. In
// particular, the snapshot ID must never pass through a JavaScript Number.
const snapshotId = 9007199254740993n;
const timestampMillis = 1735689600000;
const previousTimestampMillis = timestampMillis - 1000;
const tableUuid = "8fb646c9-0a09-4c1e-a3b4-f65b5907dc82";

const selectedMetadata = `{
  "format-version": 2,
  "table-uuid": "${tableUuid}",
  "location": "s3://display-only-bucket/table",
  "last-sequence-number": 1,
  "last-updated-ms": ${timestampMillis},
  "last-column-id": 2,
  "schemas": [
    {
      "type": "struct",
      "schema-id": 3,
      "fields": [
        {"id": 1, "name": "id", "required": true, "type": "long"},
        {"id": 2, "name": "label", "required": false, "type": "string"}
      ],
      "identifier-field-ids": [1]
    }
  ],
  "current-schema-id": 3,
  "partition-specs": [{"spec-id": 0, "fields": []}],
  "default-spec-id": 0,
  "last-partition-id": 999,
  "sort-orders": [{"order-id": 0, "fields": []}],
  "default-sort-order-id": 0,
  "properties": {"owner": "fixture", "write.format.default": "parquet"},
  "current-snapshot-id": ${snapshotId},
  "snapshots": [
    {
      "snapshot-id": ${snapshotId},
      "parent-snapshot-id": 7,
      "sequence-number": 1,
      "timestamp-ms": ${timestampMillis},
      "schema-id": 3,
      "manifest-list": "s3://display-only-bucket/unopened-list.avro",
      "summary": {"operation": "append", "total-records": "3"}
    }
  ],
  "snapshot-log": [
    {"timestamp-ms": ${previousTimestampMillis}, "snapshot-id": 7},
    {"timestamp-ms": ${timestampMillis}, "snapshot-id": ${snapshotId}}
  ],
  "metadata-log": [
    {"timestamp-ms": ${previousTimestampMillis}, "metadata-file": "file:///unopened/old.metadata.json"}
  ],
  "refs": {"main": {"snapshot-id": ${snapshotId}, "type": "branch"}}
}
`;

const unselectedMetadata = `${JSON.stringify({
  "fixture-purpose":
    "Never infer authority from the highest-looking name; this file is intentionally not Iceberg metadata.",
})}\n`;

async function main(): Promise<void> {
  const args = process.argv.slice(2);
  if (args.length !== 1 || !args[0]) {
    throw new Error(
      "Usage: bun scripts/generate-iceberg-json-fixture.ts <new-directory>",
    );
  }
  const target = resolve(args[0]);
  try {
    // No recursive creation: an existing target, including an empty directory,
    // refuses before either output file can be created or replaced.
    await mkdir(target);
  } catch (error: unknown) {
    const reason = error instanceof Error ? error.message : String(error);
    throw new Error(`Choose a new, non-existing target directory: ${target}. ${reason}`);
  }
  const metadataDirectory = join(target, "metadata");
  await mkdir(metadataDirectory);
  for (const [name, contents] of [
    ["00001.metadata.json", selectedMetadata],
    ["99999.metadata.json", unselectedMetadata],
  ] as const) {
    await writeFile(join(metadataDirectory, name), contents, {
      encoding: "utf8",
      flag: "wx",
    });
  }
  console.log(`Created synthetic selected-JSON fixture at ${target}`);
}

await main().catch((error: unknown) => {
  console.error(error instanceof Error ? error.message : String(error));
  process.exitCode = 1;
});
