import type { DocumentOverviewV1, DocumentQueryCatalogV1, QueryRelationV1 } from "./generated/wire/types";
import { utf8ByteLength } from "./api/wire";

/** Rust document.rs owns these UTF-8/encoded bounds; generated schemas also
 * enforce independent character/count/depth limits. */
export const QUERY_IDENTIFIER_MAX_BYTES = 1_024;
export const QUERY_CATALOG_MAX_HINT_BYTES = 1024 * 1024;
export const QUERY_RELATION_LABEL_MAX_BYTES = 4 * QUERY_IDENTIFIER_MAX_BYTES + 5;

export function quoteQueryIdentifier(value: string): string {
  return `"${value.replaceAll('"', '""')}"`;
}

export function quoteQueryRelation(relation: QueryRelationV1): string {
  return `${quoteQueryIdentifier(relation.schema)}.${quoteQueryIdentifier(relation.table)}`;
}

export function catalogDefaultQuery(catalog: DocumentQueryCatalogV1): string {
  return catalog.defaultTable
    ? `SELECT * FROM ${quoteQueryRelation(catalog.defaultTable)} LIMIT 100`
    : "SELECT 1";
}

/** Binding labels are opaque evidence, never parsed back into identifiers. */
export function documentQueryTableLabels(overview: DocumentOverviewV1): readonly string[] {
  return overview.queryCatalog
    ? overview.queryCatalog.tables.map((table) => quoteQueryRelation(table.relation))
    : ["data", ...(overview.queryTables ?? []).map((table) => table.name)];
}

/** Generated validators own shape/count/depth/pattern checks. These are the
 * UTF-8 aggregate and identity constraints JSON Schema cannot express. */
export function checkQueryCatalogHints(
  overview: DocumentOverviewV1,
  fail: (message: string) => never,
): void {
  const catalog = overview.queryCatalog;
  if (!catalog) return;
  if ((overview.queryColumns?.length ?? 0) > 0 || (overview.queryTables?.length ?? 0) > 0) {
    fail("Open result mixes database catalog and legacy Query hints");
  }
  let hintBytes = 0;
  let columnCount = 0;
  const charge = (component: string) => {
    const length = utf8ByteLength(component);
    if (length > QUERY_IDENTIFIER_MAX_BYTES) fail("Open Query identifier exceeds 1024 UTF-8 bytes");
    hintBytes += length;
    if (hintBytes > QUERY_CATALOG_MAX_HINT_BYTES) fail("Open Query catalog exceeds its aggregate hint byte bound");
  };
  const key = (relation: QueryRelationV1) => JSON.stringify([relation.schema, relation.table]);
  const relations = new Set<string>();
  for (const table of catalog.tables) {
    charge(table.relation.schema);
    charge(table.relation.table);
    if (relations.has(key(table.relation))) fail("Open result repeats a Query relation");
    relations.add(key(table.relation));
    columnCount += table.columns.length;
    if (columnCount > 4_096) fail("Open Query catalog exceeds its aggregate column hint bound");
    const paths = new Set<string>();
    for (const column of table.columns) {
      const path = JSON.stringify(column.segments);
      if (paths.has(path)) fail("Open result repeats a Query column path");
      paths.add(path);
      for (const segment of column.segments) charge(segment);
    }
  }
  if (catalog.defaultTable) {
    charge(catalog.defaultTable.schema);
    charge(catalog.defaultTable.table);
    if (!relations.has(key(catalog.defaultTable))) fail("Open Query default names an unknown relation");
  }
  if (utf8ByteLength(JSON.stringify(catalog)) > QUERY_CATALOG_MAX_HINT_BYTES) {
    fail("Open Query catalog exceeds its encoded hint byte bound");
  }
}
