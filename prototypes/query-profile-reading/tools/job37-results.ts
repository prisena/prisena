// PROTOTYPE / THROWAWAY (#655). Adds job-37's own 25 Result rows and its
// Executed Raw text to the sample, decoded from the Browser Mock recording.
//   bun prototypes/query-profile-reading/tools/job37-results.ts \
//     test-data/mock/documents/parquet/query-run.bin prototypes/query-profile-reading/job37-evidence.json
import { readFileSync, writeFileSync } from "node:fs";
import { tableFromIPC } from "apache-arrow";

const [recording, samplePath] = process.argv.slice(2);
const frame = readFileSync(recording);
const headerLength = frame.readUInt32BE(0);
const header = JSON.parse(frame.subarray(4, 4 + headerLength).toString("utf8"));
const table = tableFromIPC(frame.subarray(4 + headerLength));
const columns = table.schema.fields.map((field) => field.name);
const show = (value: unknown): string => {
  if (value === null || value === undefined) return "NULL";
  if (typeof value === "bigint") return value.toString();
  if (value instanceof Date) return value.toISOString();
  if (typeof value === "object" && value !== null && "toArray" in value) {
    return `[${Array.from((value as { toArray(): unknown[] }).toArray(), show).join(", ")}]`;
  }
  return String(value);
};
const rows = table.toArray().map((row) => columns.map((name) => show((row as Record<string, unknown>)[name])));
const executed = header.planEvidence.artifacts.find((artifact: { phase: { nativeId: string } }) => artifact.phase.nativeId === "physical.executed");
const sample = JSON.parse(readFileSync(samplePath, "utf8"));
sample.sql = header.sql;
sample.results = { columns, types: header.columns.map((column: { type: string }) => column.type), rows };
sample.raw = { text: executed.raw.text, originalBytes: executed.raw.originalBytes };
writeFileSync(samplePath, JSON.stringify(sample));
console.error(`${rows.length} rows × ${columns.length} columns, raw ${executed.raw.originalBytes} bytes`);
