export interface SqlDocumentCompletion {
  label: string;
  type: "variable";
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
 * Extracts identifiers already used by this Session's draft. Schema fields are
 * excluded because the SQL language extension supplies richer table-aware
 * completions for them.
 */
export function sqlDocumentCompletions(
  source: string,
  schemaFields: readonly string[],
): SqlDocumentCompletion[] {
  const schemaNames = new Set(schemaFields.flatMap((path) => path.split(".")));
  const withoutCommentsAndStrings = source
    .replace(/--[^\n]*/gu, " ")
    .replace(/\/\*[\s\S]*?(?:\*\/|$)/gu, " ")
    .replace(/'(?:''|[^'])*'/gu, " ");
  const identifiers = withoutCommentsAndStrings.match(/[\p{L}_][\p{L}\p{N}_$]*/gu) ?? [];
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
