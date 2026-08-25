import {
  lazy,
  Suspense,
  useMemo,
} from "react";
import { useI18n } from "../../i18n";
import { Tag } from "../primitives/Tag";

const LazyReadonlyJsonCodeMirror = lazy(async () => {
  const module = await import("./ReadonlyJsonCodeMirror");
  return { default: module.ReadonlyJsonCodeMirror };
});

export interface JsonCodePresentation {
  source: string;
  formatted: string | null;
}

/**
 * Formats valid JSON without parsing values back through JavaScript numbers.
 * Validation uses JSON.parse, but the formatter emits the original lexical
 * tokens, preserving 64-bit identifiers, duplicate keys, escapes, and order.
 */
export function formatJsonLosslessly(source: string): string | null {
  try {
    JSON.parse(source);
  } catch {
    return null;
  }
  const tokens = tokenizeJson(source);
  let depth = 0;
  let output = "";
  for (let index = 0; index < tokens.length; index += 1) {
    const token = tokens[index]!;
    const previous = tokens[index - 1];
    const next = tokens[index + 1];
    if (token === "{" || token === "[") {
      output += token;
      const closesImmediately = (token === "{" && next === "}")
        || (token === "[" && next === "]");
      if (!closesImmediately) {
        depth += 1;
        output += `\n${"  ".repeat(depth)}`;
      }
      continue;
    }
    if (token === "}" || token === "]") {
      const openedImmediately = (token === "}" && previous === "{")
        || (token === "]" && previous === "[");
      if (!openedImmediately) {
        depth = Math.max(0, depth - 1);
        output += `\n${"  ".repeat(depth)}`;
      }
      output += token;
      continue;
    }
    if (token === ",") {
      output += `,\n${"  ".repeat(depth)}`;
      continue;
    }
    if (token === ":") {
      output += ": ";
      continue;
    }
    output += token;
  }
  return output;
}

export function projectJsonCode(source: string): JsonCodePresentation {
  return { source, formatted: formatJsonLosslessly(source) };
}

export function ReadonlyJsonCodeViewer({
  value,
  ariaLabel,
  compact = false,
}: {
  value: string;
  ariaLabel: string;
  compact?: boolean;
}) {
  const presentation = useMemo(() => projectJsonCode(value), [value]);
  if (typeof document === "undefined") {
    return (
      <ReadonlyJsonLoadingShell
        presentation={presentation}
        ariaLabel={ariaLabel}
        compact={compact}
      />
    );
  }
  return (
    <Suspense fallback={(
      <ReadonlyJsonLoadingShell
        presentation={presentation}
        ariaLabel={ariaLabel}
        compact={compact}
      />
    )}>
      <LazyReadonlyJsonCodeMirror
        presentation={presentation}
        ariaLabel={ariaLabel}
        compact={compact}
      />
    </Suspense>
  );
}

function ReadonlyJsonLoadingShell({
  presentation,
  ariaLabel,
  compact,
}: {
  presentation: JsonCodePresentation;
  ariaLabel: string;
  compact: boolean;
}) {
  const { t } = useI18n();
  return (
    <section className={`readonly-json-viewer is-loading${compact ? " is-compact" : ""}`}>
      <header className="readonly-json-viewer__toolbar">
        <span className="readonly-json-viewer__language" aria-hidden="true">{"{}"}</span>
        <strong>JSON</strong>
        <Tag>{t("codeViewer.readOnly")}</Tag>
        <div role="group" aria-label={t("codeViewer.modeAria")}>
          <button type="button" disabled>{t("codeViewer.formatted")}</button>
          <button type="button" disabled>{t("codeViewer.source")}</button>
        </div>
      </header>
      <pre
        className="readonly-json-viewer__fallback"
        aria-label={ariaLabel}
        aria-readonly="true"
      >{presentation.formatted ?? presentation.source}</pre>
    </section>
  );
}

function tokenizeJson(source: string): string[] {
  const tokens: string[] = [];
  let cursor = 0;
  while (cursor < source.length) {
    const current = source[cursor]!;
    if (/\s/u.test(current)) {
      cursor += 1;
      continue;
    }
    if (current === '"') {
      const start = cursor;
      cursor += 1;
      while (cursor < source.length) {
        if (source[cursor] === "\\") {
          cursor += 2;
          continue;
        }
        if (source[cursor] === '"') {
          cursor += 1;
          break;
        }
        cursor += 1;
      }
      tokens.push(source.slice(start, cursor));
      continue;
    }
    if ("{}[],:".includes(current)) {
      tokens.push(current);
      cursor += 1;
      continue;
    }
    const start = cursor;
    while (
      cursor < source.length
      && !/\s/u.test(source[cursor]!)
      && !"{}[],:".includes(source[cursor]!)
    ) cursor += 1;
    tokens.push(source.slice(start, cursor));
  }
  return tokens;
}
