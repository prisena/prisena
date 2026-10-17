import { useEffect, useRef } from "react";
import {
  acceptCompletion,
  autocompletion,
  closeBrackets,
  closeBracketsKeymap,
  completionKeymap,
  ifNotIn,
  type CompletionSource,
} from "@codemirror/autocomplete";
import {
  defaultKeymap,
  history,
  historyKeymap,
  indentWithTab,
} from "@codemirror/commands";
import {
  bracketMatching,
  HighlightStyle,
  syntaxHighlighting,
} from "@codemirror/language";
import {
  keywordCompletionSource,
  schemaCompletionSource,
  sql,
  StandardSQL,
  type SQLConfig,
} from "@codemirror/lang-sql";
import { searchKeymap } from "@codemirror/search";
import { Annotation, EditorState, StateEffect } from "@codemirror/state";
import { styleTags, tags } from "@lezer/highlight";
import {
  EditorView,
  highlightActiveLine,
  keymap,
  lineNumbers,
  placeholder,
  type KeyBinding,
} from "@codemirror/view";
import {
  DATA_TABLE,
  sqlDefaultTable,
  sqlDocumentCompletions,
  sqlSchemaNames,
  type SqlCompletionSchema,
} from "./sqlCompletionModel";
import { cx } from "../../shared/classNames";

export interface SessionCodeMirrorEditorProps {
  documentId: string;
  value: string;
  ariaLabel: string;
  completion: SqlCompletionSchema;
  compact?: boolean;
  onChange(value: string): void;
}

const documents = new Map<string, EditorState>();
const callbacks = new Map<string, (value: string) => void>();
const releasedDocuments = new Set<string>();
const views = new Map<string, EditorView>();
/** A document whose editor should take focus once it is drawn (Edit SQL). */
let pendingFocus: string | null = null;

/**
 * Put the cursor in one Session's SQL editor: at once when it is drawn, or as
 * soon as it is (Edit SQL and Use this SQL first show the editor page).
 */
export function requestSqlEditorFocus(documentId: string): void {
  pendingFocus = documentId;
  const view = views.get(documentId);
  if (view) focusPending(view, documentId);
}

function focusPending(view: EditorView, documentId: string): void {
  if (pendingFocus !== documentId) return;
  pendingFocus = null;
  // After the page that hosts it is shown and laid out.
  requestAnimationFrame(() => view.focus());
}
const externalDraftSync = Annotation.define<boolean>();
const PrisenaSQL = StandardSQL.configureLanguage({
  props: [styleTags({ QuotedIdentifier: tags.variableName })],
}, "PrisenaSQL");

export const sqlCompletionAcceptanceKeymap: readonly KeyBinding[] = [
  { key: "Tab", run: acceptCompletion },
  indentWithTab,
];

export function sqlEditorConfigurationIdentity(
  ariaLabel: string,
  completion: SqlCompletionSchema,
): string {
  return JSON.stringify([ariaLabel, completion.fields, completion.tables]);
}

export function releaseCodeMirrorDocument(documentId: string) {
  documents.delete(documentId);
  callbacks.delete(documentId);
  releasedDocuments.add(documentId);
}

export function SessionCodeMirrorEditor({
  documentId,
  value,
  ariaLabel,
  completion,
  compact = false,
  onChange,
}: SessionCodeMirrorEditorProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const onChangeRef = useRef(onChange);
  const configurationIdentity = sqlEditorConfigurationIdentity(
    ariaLabel,
    completion,
  );
  onChangeRef.current = onChange;

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    // React Strict Mode may run setup → cleanup → setup without another render.
    // Re-register here so the restored EditorState always reaches the reducer.
    callbacks.set(documentId, (next) => onChangeRef.current(next));
    const wasReleased = releasedDocuments.delete(documentId);
    const retained = wasReleased ? undefined : documents.get(documentId);
    const extensions = editorExtensions(documentId, ariaLabel, completion);
    // A draft replaced while its editor was not drawn (Use this SQL from a
    // Run page) is applied as an edit of the retained state, so Undo still
    // brings the previous SQL back.
    const initial = retained === undefined
      ? EditorState.create({ doc: value, extensions })
      : retained.doc.toString() === value
        ? retained
        : retained.update({
            annotations: externalDraftSync.of(true),
            changes: { from: 0, to: retained.doc.length, insert: value },
          }).state;
    const view = new EditorView({ state: initial, parent: host });
    viewRef.current = view;
    views.set(documentId, view);
    focusPending(view, documentId);
    return () => {
      if (releasedDocuments.has(documentId)) documents.delete(documentId);
      else documents.set(documentId, view.state);
      callbacks.delete(documentId);
      if (views.get(documentId) === view) views.delete(documentId);
      view.destroy();
      viewRef.current = null;
    };
  }, [documentId]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    view.dispatch({
      effects: StateEffect.reconfigure.of(
        editorExtensions(documentId, ariaLabel, completion),
      ),
    });
  }, [configurationIdentity, documentId]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view || view.state.doc.toString() === value) return;
    view.dispatch({
      annotations: externalDraftSync.of(true),
      changes: { from: 0, to: view.state.doc.length, insert: value },
    });
  }, [value]);

  return (
    <div
      className={cx("sql-editor", "sql-editor--codemirror", compact && "is-compact")}
      ref={hostRef}
      data-sql-document={documentId}
    />
  );
}

function sqlConfiguration(completion: SqlCompletionSchema): SQLConfig {
  const schema: Record<string, string[]> = { [DATA_TABLE]: [...completion.fields] };
  for (const table of completion.tables) schema[table.name] = [...table.columns];
  return {
    dialect: PrisenaSQL,
    schema,
    defaultTable: DATA_TABLE,
    upperCaseKeywords: true,
  };
}

/**
 * Tables, and the columns of a table after its name and a dot; unqualified
 * columns complete from the one Session table the draft reads.
 */
export function sqlSchemaCompletionSource(completion: SqlCompletionSchema): CompletionSource {
  const sqlConfig = sqlConfiguration(completion);
  const tableNames = completion.tables.map((table) => table.name);
  const tableSources = new Map<string, CompletionSource>();
  return (context) => {
    const defaultTable = sqlDefaultTable(context.state.doc.toString(), tableNames);
    let source = tableSources.get(defaultTable);
    if (!source) {
      source = schemaCompletionSource({ ...sqlConfig, defaultTable });
      tableSources.set(defaultTable, source);
    }
    return source(context);
  };
}

function editorExtensions(
  documentId: string,
  ariaLabel: string,
  completion: SqlCompletionSchema,
) {
  const sqlConfig = sqlConfiguration(completion);
  const schemaSource = sqlSchemaCompletionSource(completion);
  const schemaNames = sqlSchemaNames(completion);
  const documentCompletionSource: CompletionSource = ifNotIn(
    ["String", "LineComment", "BlockComment"],
    (context) => {
      const word = context.matchBefore(/[\p{L}\p{N}_$]*$/u);
      if (!context.explicit && (!word || word.from === word.to)) return null;
      return {
        from: word?.from ?? context.pos,
        options: sqlDocumentCompletions(context.state.doc.toString(), schemaNames)
          .filter((completion) => completion.label !== word?.text),
        validFor: /^[\p{L}\p{N}_$]*$/u,
      };
    },
  );
  return [
    lineNumbers(),
    highlightActiveLine(),
    history(),
    bracketMatching(),
    closeBrackets(),
    autocompletion({
      activateOnTyping: true,
      activateOnTypingDelay: 75,
      maxRenderedOptions: 80,
      override: [
        schemaSource,
        keywordCompletionSource(PrisenaSQL, true),
        documentCompletionSource,
      ],
    }),
    syntaxHighlighting(vscodeSqlHighlightStyle),
    sql(sqlConfig),
    keymap.of([
      ...sqlCompletionAcceptanceKeymap,
      ...closeBracketsKeymap,
      ...defaultKeymap,
      ...searchKeymap,
      ...historyKeymap,
      ...completionKeymap,
    ]),
    placeholder("SELECT * FROM data LIMIT 100"),
    EditorView.contentAttributes.of({
      "aria-label": ariaLabel,
      autocapitalize: "off",
      autocomplete: "off",
      autocorrect: "off",
      spellcheck: "false",
    }),
    EditorView.lineWrapping,
    EditorView.updateListener.of((update) => {
      if (
        update.docChanged
        && !update.transactions.some((transaction) => (
          transaction.annotation(externalDraftSync)
        ))
      ) {
        callbacks.get(documentId)?.(update.state.doc.toString());
      }
    }),
    EditorView.theme({
      "&": {
        height: "100%",
        color: "var(--text-code)",
        backgroundColor: "var(--surface-code)",
      },
      ".cm-content": {
        caretColor: "var(--accent)",
        fontFamily: "var(--font-mono)",
        fontSize: "10.5px",
        lineHeight: "19px",
      },
      ".cm-cursor": { borderLeftColor: "var(--accent)" },
      ".cm-gutters": {
        color: "var(--syntax-line-number)",
        backgroundColor: "var(--surface-header)",
        borderRightColor: "var(--border-subtle)",
        fontSize: "9px",
      },
      ".cm-activeLine, .cm-activeLineGutter": {
        backgroundColor: "color-mix(in srgb, var(--accent-soft) 72%, transparent)",
      },
      ".cm-selectionBackground, &.cm-focused .cm-selectionBackground": {
        backgroundColor: "var(--selection-row)",
      },
      ".cm-scroller": { overflow: "auto" },
      "&.cm-focused": {
        outline: "none",
      },
    }),
  ];
}

const vscodeSqlHighlightStyle = HighlightStyle.define([
  { tag: tags.keyword, color: "var(--sql-syntax-keyword)" },
  { tag: [tags.name, tags.variableName, tags.propertyName, tags.typeName], color: "var(--sql-syntax-identifier)" },
  { tag: [tags.string, tags.character, tags.attributeValue], color: "var(--sql-syntax-string)" },
  { tag: [tags.number, tags.bool, tags.null], color: "var(--sql-syntax-number)" },
  { tag: [tags.lineComment, tags.blockComment, tags.comment], color: "var(--sql-syntax-comment)", fontStyle: "italic" },
  { tag: [tags.operator, tags.operatorKeyword], color: "var(--sql-syntax-operator)" },
  { tag: [tags.punctuation, tags.separator, tags.bracket], color: "var(--sql-syntax-punctuation)" },
]);
