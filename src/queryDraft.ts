import type { SchemaField } from "./types";

/** Build the first editable query from the logical top-level Parquet schema. */
export function defaultQueryForSchema(schema: SchemaField[]): string {
  if (schema.length === 0) {
    return 'SELECT\n  1 AS "no_columns_reported"\nFROM data\nLIMIT 0';
  }
  const fields = schema.map((field) => `  ${quoteIdentifier(field.name)}`);
  return `SELECT\n${fields.join(",\n")}\nFROM data`;
}

function quoteIdentifier(identifier: string): string {
  return `"${identifier.replaceAll('"', '""')}"`;
}
