import type { DocumentQueryCatalogV1 } from "../../generated/wire/types";
import { quoteQueryRelation } from "../../queryCatalog";

export interface SqlDocumentCompletion {
  label: string;
  type: "variable";
}

/** One table beside `data` the SQL editor completes, with its columns. */
export interface SqlCompletionTable {
  readonly name: string;
  readonly columns: readonly string[];
}

/** What a Session's SQL editor completes. */
export interface SqlCompletionSchema {
  /** Present, even empty, for exact schema-qualified database hints. */
  readonly catalog?: DocumentQueryCatalogV1;
  /** `data`'s field names, struct members as `parent.member`. */
  readonly fields: readonly string[];
  /** The tables the Session's Query reads beside `data`. */
  readonly tables: readonly SqlCompletionTable[];
}

/** The Query table every Session registers: its own rows. */
export const DATA_TABLE = "data";

/** Every name the schema completes: its tables and their columns. */
export function sqlSchemaNames(schema: SqlCompletionSchema): string[] {
  if (schema.catalog) return schema.catalog.tables.flatMap((table) => [
    table.relation.schema, table.relation.table, ...table.columns.flatMap((column) => column.segments),
  ]);
  return [
    DATA_TABLE,
    ...schema.fields,
    ...schema.tables.flatMap((table) => [table.name, ...table.columns]),
  ];
}

export function sqlBindingLabels(schema: SqlCompletionSchema): readonly string[] {
  return schema.catalog
    ? schema.catalog.tables.map((table) => quoteQueryRelation(table.relation))
    : [DATA_TABLE, ...schema.tables.map((table) => table.name)];
}

function withoutCommentsAndStrings(source: string): string {
  return source
    .replace(/--[^\n]*/gu, " ")
    .replace(/\/\*[\s\S]*?(?:\*\/|$)/gu, " ")
    .replace(/'(?:''|[^'])*'/gu, " ");
}

/**
 * The table whose columns complete without a qualifier: the one Session
 * table the draft reads after `FROM` or `JOIN`, or `data` when it reads
 * several or none.
 */
export function sqlDefaultTable(source: string, tableNames: readonly string[]): string {
  const tables = new Set([DATA_TABLE, ...tableNames]);
  const read = new Set<string>();
  for (const match of withoutCommentsAndStrings(source)
    .matchAll(/\b(?:from|join)\s+"?([\p{L}_][\p{L}\p{N}_$]*)/giu)) {
    const name = match[1]!.toLowerCase();
    if (tables.has(name)) read.add(name);
  }
  return read.size === 1 ? [...read][0]! : DATA_TABLE;
}

const MAX_DOCUMENT_COMPLETIONS = 128;
const SQL_WORDS = new Set([
  "ALL", "AND", "AS", "ASC", "BETWEEN", "BY", "CASE", "CAST", "CROSS",
  "DESC", "DISTINCT", "ELSE", "END", "EXISTS", "FALSE", "FILTER", "FIRST",
  "FROM", "FULL", "GROUP", "HAVING", "IN", "INNER", "IS", "JOIN", "LAST",
  "LEFT", "LIKE", "LIMIT", "NOT", "NULL", "NULLS", "OFFSET", "ON", "OR",
  "ORDER", "OUTER", "OVER", "PARTITION", "RIGHT", "ROWS", "SELECT", "THEN",
  "TRUE", "UNION", "WHEN", "WHERE", "WINDOW", "WITH",
]);

/**
 * Extracts identifiers already used by this Session's draft. Schema names
 * (tables and their fields) are excluded because the SQL language extension
 * supplies richer table-aware completions for them.
 */
export function sqlDocumentCompletions(
  source: string,
  schemaFields: readonly string[],
): SqlDocumentCompletion[] {
  const schemaNames = new Set(schemaFields.flatMap((path) => path.split(".")));
  const identifiers = withoutCommentsAndStrings(source).match(/[\p{L}_][\p{L}\p{N}_$]*/gu) ?? [];
  const unique = new Set<string>();
  for (const identifier of identifiers) {
    if (SQL_WORDS.has(identifier.toUpperCase()) || schemaNames.has(identifier)) continue;
    unique.add(identifier);
    if (unique.size >= MAX_DOCUMENT_COMPLETIONS) break;
  }
  return [...unique]
    .sort((left, right) => left < right ? -1 : left > right ? 1 : 0)
    .map((label) => ({ label, type: "variable" }));
}
