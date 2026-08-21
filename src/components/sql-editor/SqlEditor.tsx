import {
  Suspense,
  useMemo,
  useRef,
  type HTMLAttributes,
  type UIEvent,
} from "react";
import type { SchemaField } from "../../types";
import { LazyCodeMirrorEditor } from "./LazyCodeMirrorEditor";
import { cx } from "../../shared/classNames";

export type SqlTokenKind =
  | "comment"
  | "identifier"
  | "keyword"
  | "number"
  | "operator"
  | "punctuation"
  | "string"
  | "whitespace";

export interface SqlToken {
  kind: SqlTokenKind;
  value: string;
}

const SQL_KEYWORDS = new Set([
  "ALL",
  "AND",
  "ANY",
  "AS",
  "ASC",
  "BETWEEN",
  "BY",
  "CASE",
  "CAST",
  "CROSS",
  "CURRENT_DATE",
  "CURRENT_TIME",
  "CURRENT_TIMESTAMP",
  "DATE",
  "DESC",
  "DISTINCT",
  "ELSE",
  "END",
  "ESCAPE",
  "EXCEPT",
  "EXISTS",
  "EXPLAIN",
  "EXTRACT",
  "FALSE",
  "FETCH",
  "FILTER",
  "FIRST",
  "FOLLOWING",
  "FROM",
  "FULL",
  "GROUP",
  "HAVING",
  "ILIKE",
  "IN",
  "INNER",
  "INTERSECT",
  "INTERVAL",
  "IS",
  "JOIN",
  "LAST",
  "LATERAL",
  "LEFT",
  "LIKE",
  "LIMIT",
  "NATURAL",
  "NOT",
  "NULL",
  "NULLS",
  "OFFSET",
  "ON",
  "OR",
  "ORDER",
  "OUTER",
  "OVER",
  "PARTITION",
  "PRECEDING",
  "QUALIFY",
  "RANGE",
  "RECURSIVE",
  "RIGHT",
  "ROW",
  "ROWS",
  "SELECT",
  "TABLE",
  "THEN",
  "TRUE",
  "UNBOUNDED",
  "UNION",
  "UNNEST",
  "USING",
  "VALUES",
  "WHEN",
  "WHERE",
  "WINDOW",
  "WITH",
]);

const isIdentifierStart = (value: string) => /[\p{L}_]/u.test(value);
const isIdentifierPart = (value: string) => /[\p{L}\p{N}_$]/u.test(value);
const isDigit = (value: string) => value >= "0" && value <= "9";

/**
 * A presentation-only tokenizer. It never interprets SQL or changes the draft;
 * the textarea remains the sole editable value submitted to DataFusion.
 */
export function tokenizeSql(source: string): SqlToken[] {
  const tokens: SqlToken[] = [];
  let cursor = 0;

  const push = (kind: SqlTokenKind, end: number) => {
    tokens.push({ kind, value: source.slice(cursor, end) });
    cursor = end;
  };

  while (cursor < source.length) {
    const start = cursor;
    const current = source[cursor];
    const next = source[cursor + 1];

    if (/\s/u.test(current)) {
      let end = cursor + 1;
      while (end < source.length && /\s/u.test(source[end])) end += 1;
      push("whitespace", end);
      continue;
    }

    if (current === "-" && next === "-") {
      const lineEnd = source.indexOf("\n", cursor + 2);
      push("comment", lineEnd === -1 ? source.length : lineEnd);
      continue;
    }

    if (current === "/" && next === "*") {
      const commentEnd = source.indexOf("*/", cursor + 2);
      push("comment", commentEnd === -1 ? source.length : commentEnd + 2);
      continue;
    }

    if (current === "'") {
      let end = cursor + 1;
      while (end < source.length) {
        if (source[end] === "'" && source[end + 1] === "'") {
          end += 2;
          continue;
        }
        if (source[end] === "'") {
          end += 1;
          break;
        }
        end += 1;
      }
      push("string", end);
      continue;
    }

    if (current === "$") {
      const delimiter = source.slice(cursor).match(/^\$(?:[\p{L}_][\p{L}\p{N}_]*)?\$/u)?.[0];
      if (delimiter) {
        const closing = source.indexOf(delimiter, cursor + delimiter.length);
        push("string", closing === -1 ? source.length : closing + delimiter.length);
        continue;
      }
    }

    if (current === '"' || current === "`") {
      const delimiter = current;
      let end = cursor + 1;
      while (end < source.length) {
        if (source[end] === delimiter && source[end + 1] === delimiter) {
          end += 2;
          continue;
        }
        if (source[end] === delimiter) {
          end += 1;
          break;
        }
        end += 1;
      }
      push("identifier", end);
      continue;
    }

    if (current === "[") {
      const closing = source.indexOf("]", cursor + 1);
      push("identifier", closing === -1 ? source.length : closing + 1);
      continue;
    }

    if (isDigit(current) || (current === "." && isDigit(next ?? ""))) {
      const remainder = source.slice(cursor);
      const number = remainder.match(/^(?:0[xX][\dA-Fa-f]+|(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?)/u)?.[0];
      if (number) {
        push("number", cursor + number.length);
        continue;
      }
    }

    if (isIdentifierStart(current)) {
      let end = cursor + 1;
      while (end < source.length && isIdentifierPart(source[end])) end += 1;
      const value = source.slice(cursor, end);
      push(SQL_KEYWORDS.has(value.toUpperCase()) ? "keyword" : "identifier", end);
      continue;
    }

    if ("+-*/%<>=!~|&^:".includes(current)) {
      let end = cursor + 1;
      while (end < source.length && "+-*/%<>=!~|&^:".includes(source[end])) end += 1;
      push("operator", end);
      continue;
    }

    push("punctuation", start + 1);
  }

  return tokens;
}

export function SqlEditor({
  documentId,
  value,
  ariaLabel,
  completionFields,
  onChange,
  compact = false,
}: {
  documentId: string;
  value: string;
  ariaLabel: string;
  completionFields: readonly string[];
  onChange(value: string): void;
  compact?: boolean;
}) {
  return (
    <Suspense
      fallback={(
        <SqlEditorLoadingShell
          value={value}
          ariaLabel={ariaLabel}
          compact={compact}
        />
      )}
    >
      <LazyCodeMirrorEditor
        documentId={documentId}
        value={value}
        ariaLabel={ariaLabel}
        completionFields={completionFields}
        compact={compact}
        onChange={onChange}
      />
    </Suspense>
  );
}

export function SqlEditorLoadingShell({
  value,
  ariaLabel,
  compact = false,
}: {
  value: string;
  ariaLabel: string;
  compact?: boolean;
}) {
  const lineCount = Math.max(1, value.split("\n").length);
  return (
    <div
      className={cx(
        "sql-editor",
        "sql-editor--codemirror",
        "sql-editor--loading",
        compact && "is-compact",
      )}
      role="textbox"
      aria-label={ariaLabel}
      aria-busy="true"
      aria-readonly="true"
    >
      <div className="sql-editor-loading__gutter" aria-hidden="true">
        {Array.from({ length: lineCount }, (_, index) => <span key={index}>{index + 1}</span>)}
      </div>
      <pre className="sql-editor-loading__content" aria-hidden="true">{value}</pre>
    </div>
  );
}

export function sqlCompletionFields(schema: readonly SchemaField[]): string[] {
  const fields: string[] = [];
  const visit = (items: readonly SchemaField[], prefix: string) => {
    for (const field of items) {
      const path = prefix ? `${prefix}.${field.name}` : field.name;
      if (field.children?.length) visit(field.children, path);
      else fields.push(path);
    }
  };
  visit(schema, "");
  return fields;
}

export function SqlEditorFallback({
  value,
  ariaLabel,
  onChange,
  compact = false,
}: {
  value: string;
  ariaLabel: string;
  onChange(value: string): void;
  compact?: boolean;
}) {
  const gutterRef = useRef<HTMLDivElement>(null);
  const highlightRef = useRef<HTMLDivElement>(null);
  const tokens = useMemo(() => tokenizeSql(value), [value]);
  const lineCount = useMemo(() => Math.max(1, value.split("\n").length), [value]);
  const className = compact ? "sql-editor is-compact" : "sql-editor";

  const synchronizeScroll = (event: UIEvent<HTMLTextAreaElement>) => {
    const textarea = event.currentTarget;
    if (highlightRef.current) {
      highlightRef.current.scrollTop = textarea.scrollTop;
      highlightRef.current.scrollLeft = textarea.scrollLeft;
    }
    if (gutterRef.current) gutterRef.current.scrollTop = textarea.scrollTop;
  };

  return (
    <div className={className}>
      <div ref={gutterRef} className="sql-gutter" aria-hidden="true">
        <div className="sql-gutter__content">
          {Array.from({ length: lineCount }, (_, index) => <span key={index}>{index + 1}</span>)}
        </div>
      </div>
      <div className="sql-editor__code">
        <div ref={highlightRef} className="sql-editor__highlight" aria-hidden="true">
          <pre>
            {tokens.map((token, index) => token.kind === "whitespace"
              ? token.value
              : (
                  <span key={`${index}-${token.kind}`} className={`sql-token sql-token--${token.kind}`}>
                    {token.value}
                  </span>
                ))}
            {value.endsWith("\n") ? " " : null}
          </pre>
        </div>
        <textarea
          aria-label={ariaLabel}
          autoCapitalize="off"
          autoComplete="off"
          autoCorrect="off"
          spellCheck={false}
          wrap="soft"
          value={value}
          onChange={(event) => onChange(event.target.value)}
          onScroll={synchronizeScroll}
        />
      </div>
    </div>
  );
}

export function SqlHighlightedCode({
  value,
  className,
  ...props
}: {
  value: string;
  className?: string;
} & Omit<HTMLAttributes<HTMLPreElement>, "children">) {
  const tokens = useMemo(() => tokenizeSql(value), [value]);
  return (
    <pre className={className} {...props}>
      <code className="sql-highlighted-code__tokens">
        {tokens.map((token, index) => token.kind === "whitespace"
          ? token.value
          : (
              <span key={`${index}-${token.kind}`} className={`sql-token sql-token--${token.kind}`}>
                {token.value}
              </span>
            ))}
      </code>
    </pre>
  );
}
