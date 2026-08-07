import type { FileOverview, SchemaField } from "./types";

/**
 * The first editable query for a target, listing the columns its query surface
 * actually exposes. A Paimon table's surface is its logical view, so the Paimon
 * system columns are deliberately absent: they are reachable through Physical
 * File Rows, and putting them here would invite reading a file's rows as the
 * table's.
 */
export function defaultQueryForOverview(overview: FileOverview): string {
  return overview.targetKind === "parquetFile"
    ? defaultQueryForSchema(overview.schema)
    : defaultQueryForColumns(overview.fields.map((field) => field.name));
}

/** Build the first editable query from the logical top-level Parquet schema. */
export function defaultQueryForSchema(schema: SchemaField[]): string {
  return defaultQueryForColumns(schema.map((field) => field.name));
}

export function defaultQueryForColumns(names: readonly string[]): string {
  if (names.length === 0) {
    return 'SELECT\n  1 AS "no_columns_reported"\nFROM data\nLIMIT 0';
  }
  const fields = names.map((name) => `  ${quoteIdentifier(name)}`);
  return `SELECT\n${fields.join(",\n")}\nFROM data`;
}

function quoteIdentifier(identifier: string): string {
  return `"${identifier.replaceAll('"', '""')}"`;
}
