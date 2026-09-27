/** Build the first editable query from a target's top-level columns. */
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
