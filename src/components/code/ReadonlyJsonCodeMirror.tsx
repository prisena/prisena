import {
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  bracketMatching,
  foldAll,
  foldGutter,
  foldKeymap,
  HighlightStyle,
  syntaxHighlighting,
  unfoldAll,
} from "@codemirror/language";
import { json } from "@codemirror/lang-json";
import { search, searchKeymap } from "@codemirror/search";
import { EditorState } from "@codemirror/state";
import { tags } from "@lezer/highlight";
import {
  EditorView,
  highlightActiveLine,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
} from "@codemirror/view";
import { useI18n } from "../../i18n";
import type { JsonCodePresentation } from "./ReadonlyJsonCodeViewer";
import { Tag } from "../primitives/Tag";

export function ReadonlyJsonCodeMirror({
  presentation,
  ariaLabel,
  compact,
}: {
  presentation: JsonCodePresentation;
  ariaLabel: string;
  compact: boolean;
}) {
  const { t } = useI18n();
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const [mode, setMode] = useState<"formatted" | "source">(
    presentation.formatted === null ? "source" : "formatted",
  );
  const text = mode === "formatted" && presentation.formatted !== null
    ? presentation.formatted
    : presentation.source;
  const height = useMemo(() => {
    const lines = Math.max(1, text.split("\n").length);
    return Math.min(compact ? 280 : 420, Math.max(compact ? 150 : 190, lines * 19 + 18));
  }, [compact, text]);

  useEffect(() => {
    setMode(presentation.formatted === null ? "source" : "formatted");
  }, [presentation.source]);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: text,
        extensions: readonlyJsonExtensions(ariaLabel),
      }),
    });
    viewRef.current = view;
    return () => {
      view.destroy();
      viewRef.current = null;
    };
  }, [ariaLabel]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view || view.state.doc.toString() === text) return;
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: text },
    });
  }, [text]);

  return (
    <section className={`readonly-json-viewer${compact ? " is-compact" : ""}`}>
      <header className="readonly-json-viewer__toolbar">
        <span className="readonly-json-viewer__language" aria-hidden="true">{"{}"}</span>
        <strong>JSON</strong>
        <Tag>{t("codeViewer.readOnly")}</Tag>
        <div role="group" aria-label={t("codeViewer.modeAria")}>
          <button
            type="button"
            aria-pressed={mode === "formatted"}
            disabled={presentation.formatted === null}
            onClick={() => setMode("formatted")}
          >{t("codeViewer.formatted")}</button>
          <button
            type="button"
            aria-pressed={mode === "source"}
            onClick={() => setMode("source")}
          >{t("codeViewer.source")}</button>
        </div>
        <div role="group" aria-label={t("codeViewer.foldingAria")}>
          <button
            type="button"
            onClick={() => {
              const view = viewRef.current;
              if (view) foldAll(view);
            }}
          >{t("codeViewer.collapseAll")}</button>
          <button
            type="button"
            onClick={() => {
              const view = viewRef.current;
              if (view) unfoldAll(view);
            }}
          >{t("codeViewer.expandAll")}</button>
        </div>
      </header>
      <div
        ref={hostRef}
        className="readonly-json-viewer__editor"
        style={{ height }}
      />
    </section>
  );
}

export function readonlyJsonExtensions(ariaLabel: string) {
  return [
    lineNumbers(),
    foldGutter(),
    highlightActiveLine(),
    highlightActiveLineGutter(),
    bracketMatching(),
    json(),
    search({ top: true }),
    syntaxHighlighting(vscodeJsonHighlightStyle),
    keymap.of([...foldKeymap, ...searchKeymap]),
    EditorState.readOnly.of(true),
    EditorView.editable.of(false),
    EditorView.lineWrapping,
    EditorView.contentAttributes.of({
      "aria-label": ariaLabel,
      "aria-readonly": "true",
      autocapitalize: "off",
      autocomplete: "off",
      autocorrect: "off",
      spellcheck: "false",
    }),
    EditorView.theme({
      "&": {
        height: "100%",
        color: "var(--text-code)",
        backgroundColor: "var(--surface-code)",
      },
      ".cm-content": {
        caretColor: "transparent",
        fontFamily: "SFMono-Regular, Menlo, monospace",
        fontSize: "11px",
        lineHeight: "19px",
      },
      ".cm-gutters": {
        color: "var(--syntax-line-number)",
        backgroundColor: "var(--surface-header)",
        borderRightColor: "var(--border-subtle)",
        fontSize: "11px",
      },
      ".cm-activeLine, .cm-activeLineGutter": {
        backgroundColor: "color-mix(in srgb, var(--accent-soft) 52%, transparent)",
      },
      ".cm-selectionBackground, &.cm-focused .cm-selectionBackground": {
        backgroundColor: "var(--selection-row)",
      },
      ".cm-scroller": { overflow: "auto" },
      ".cm-foldGutter .cm-gutterElement": {
        color: "var(--text-muted)",
        cursor: "pointer",
      },
      "&.cm-focused": { outline: "none" },
    }),
  ];
}

const vscodeJsonHighlightStyle = HighlightStyle.define([
  { tag: tags.propertyName, color: "var(--sql-syntax-identifier)" },
  { tag: [tags.string, tags.special(tags.string)], color: "var(--sql-syntax-string)" },
  { tag: [tags.number, tags.bool, tags.null], color: "var(--sql-syntax-number)" },
  { tag: [tags.punctuation, tags.separator, tags.bracket], color: "var(--sql-syntax-punctuation)" },
  { tag: tags.invalid, color: "var(--status-danger-fg)", textDecoration: "underline" },
]);
