import type { SchemaField } from "../types";

/** Counts the complete retained schema, independently of tree disclosure. */
export function summarizeParquetSchema(fields: readonly SchemaField[]) {
  const summary = { nodes: 0, topLevelFields: fields.length, leafFields: 0, groups: 0, maxDepth: 0 };
  const visit = (nodes: readonly SchemaField[], depth: number) => {
    for (const field of nodes) {
      summary.nodes += 1;
      summary.maxDepth = Math.max(summary.maxDepth, depth);
      if (field.physicalTypeFamily === "nested" || field.children?.length) summary.groups += 1;
      else summary.leafFields += 1;
      visit(field.children ?? [], depth + 1);
    }
  };
  visit(fields, 1);
  return summary;
}

export function findSchemaTrace(
  fields: readonly SchemaField[],
  fieldId: string,
): SchemaField[] | null {
  for (const field of fields) {
    if (field.id === fieldId) return [field];
    const childTrace = findSchemaTrace(field.children ?? [], fieldId);
    if (childTrace) return [field, ...childTrace];
  }
  return null;
}
