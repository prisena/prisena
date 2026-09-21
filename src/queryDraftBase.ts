import type { SchemaField } from "./types";

/** Build the first editable query from a logical top-level schema. */
export function defaultQueryForSchema(schema: readonly SchemaField[]): string {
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
