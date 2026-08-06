import type { SchemaField } from "../types";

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
