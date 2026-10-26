import { useEffect, useRef } from "react";
import {
  acceptCompletion,
  autocompletion,
  closeBrackets,
  closeBracketsKeymap,
  closeCompletion,
  CompletionContext,
  completionKeymap,
  ifNotIn,
  type Completion,
  type CompletionResult,
  type CompletionSource,
} from "@codemirror/autocomplete";
import {
  defaultKeymap,
  history,
  historyKeymap,
  indentWithTab,
  isolateHistory,
} from "@codemirror/commands";
import {
  bracketMatching,
  HighlightStyle,
  syntaxTree,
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
import { Annotation, EditorState, StateEffect, type Extension } from "@codemirror/state";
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
import { forgetPriorSqlDraft, takePriorSqlDraft } from "./sqlDraftHistory";
import { catalogDefaultQuery, quoteQueryIdentifier, QUERY_IDENTIFIER_MAX_BYTES } from "../../queryCatalog";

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
  if (views.has(documentId)) focusPending(documentId);
}

function focusPending(documentId: string): void {
  if (pendingFocus !== documentId) return;
  // After the page that hosts it is shown and laid out; the view is looked
  // up then, so a setup, cleanup and setup in one commit (StrictMode) still
  // focuses the editor that stayed.
  requestAnimationFrame(() => {
    if (pendingFocus !== documentId) return;
    const view = views.get(documentId);
    if (!view) return;
    pendingFocus = null;
    view.focus();
  });
}
const externalDraftSync = Annotation.define<boolean>();
const PrisenaSQL = StandardSQL.configureLanguage({
  props: [styleTags({ QuotedIdentifier: tags.variableName })],
}, "PrisenaSQL");

export const sqlCompletionAcceptanceKeymap: readonly KeyBinding[] = [
  { key: "Tab", run: acceptCompletion },
  indentWithTab,
];

/**
 * ⌘↩ is Run (#658 Q1). The editor binds nothing to it: `defaultKeymap`'s
 * Mod-Enter, which inserts a blank line, is left out, so the key reaches the
 * Workbench's Query input unhandled and that input both runs and keeps the
 * newline out. While the completion list is open it has the keys as a
 * popover does (#658 Q2, Q5; `workbenchOverlays`): the first ⌘↩, or the
 * Query menu's Run, closes it and runs nothing, the next runs, and ⌘. closes
 * it as Escape does. A word typed out in full leaves no list open
 * (`withoutWordAsTyped`). ⌘F stays CodeMirror's own find.
 */
const RUN_KEY = "Mod-Enter";

export const sqlEditorKeymap: readonly KeyBinding[] = [
  ...sqlCompletionAcceptanceKeymap,
  ...closeBracketsKeymap,
  ...defaultKeymap.filter((binding) => binding.key !== RUN_KEY && binding.mac !== RUN_KEY),
  ...searchKeymap,
  ...historyKeymap,
  ...completionKeymap,
];

export function sqlEditorConfigurationIdentity(
  ariaLabel: string,
  completion: SqlCompletionSchema,
): string {
  const catalog = completion.catalog;
  return JSON.stringify([ariaLabel, catalog ? [
    "schemas", catalog.tables.map((table) => [table.relation.schema, table.relation.table,
      table.columns.map((column) => column.segments)]),
    catalog.defaultTable ? [catalog.defaultTable.schema, catalog.defaultTable.table] : null,
  ] : ["data", completion.fields, completion.tables]]);
}

export function releaseCodeMirrorDocument(documentId: string) {
  forgetPriorSqlDraft(documentId);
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
    // Without retained state, a draft noted before a replacement is where the
    // editor's history starts, so Undo can bring it back.
    // A note is only for an editor without state; one that has state applies
    // the replacement as its own edit, so the note is dropped either way.
    const initial = startingEditorState(retained, takePriorSqlDraft(documentId), value, extensions);
    const view = new EditorView({ state: initial, parent: host });
    viewRef.current = view;
    views.set(documentId, view);
    focusPending(documentId);
    return () => {
      // Put away — by Back or Forward too, which a completion list does not
      // hold back — an editor keeps its draft and history, never an open list.
      closeCompletion(view);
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
    // A drawn editor takes a replacement as its own undoable edit.
    if (view) forgetPriorSqlDraft(documentId);
    if (!view || view.state.doc.toString() === value) return;
    view.dispatch({
      annotations: [externalDraftSync.of(true), isolateHistory.of("full")],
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

/**
 * The state an editor mounts with: its retained state, or one started from a
 * draft noted before a replacement, with the current draft applied as an
 * edit either way, so Undo brings back what was replaced.
 */
export function startingEditorState(
  retained: EditorState | undefined,
  prior: string | undefined,
  value: string,
  extensions: Extension,
): EditorState {
  const base = retained ?? (prior !== undefined ? EditorState.create({ doc: prior, extensions }) : undefined);
  if (base === undefined) return EditorState.create({ doc: value, extensions });
  if (base.doc.toString() === value) return base;
  return base.update({
    annotations: [externalDraftSync.of(true), isolateHistory.of("full")],
    changes: { from: 0, to: base.doc.length, insert: value },
  }).state;
}

function sqlConfiguration(completion: SqlCompletionSchema): SQLConfig {
  if (completion.catalog) return { dialect: PrisenaSQL, schema: {}, upperCaseKeywords: true };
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
  if (completion.catalog) return catalogCompletionSource(completion.catalog);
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

type SqlToken = ReturnType<typeof syntaxTree>["topNode"];

function priorSqlToken(node: SqlToken): SqlToken {
  const cursor = node.cursor().moveTo(node.from, -1);
  while (/Comment/u.test(cursor.name)) cursor.moveTo(cursor.from, -1);
  return cursor.node;
}

function identifierStart(token: SqlToken): SqlToken | null {
  if (token.name !== "QuotedIdentifier") return token;
  let first = token;
  // The SQL tokenizer represents doubled quotes as adjacent quoted tokens.
  // Join only contiguous pieces, within the maximum escaped component span.
  for (;;) {
    const previous = priorSqlToken(first);
    if (previous.name !== "QuotedIdentifier" || previous.to !== first.from) return first;
    if (token.to - previous.from > 2 * QUERY_IDENTIFIER_MAX_BYTES + 2) return null;
    first = previous;
  }
}

function queryIdentifier(state: EditorState, token: SqlToken): string | null {
  const first = identifierStart(token);
  if (!first) return null;
  const text = state.sliceDoc(first.from, token.to);
  return token.name === "QuotedIdentifier"
    ? text.slice(1, -1).replaceAll('""', '"')
    : text.toLowerCase();
}

/** Database completion follows explicit qualified components and withholds
 * guesses about unqualified tables, aliases and CTEs. */
function catalogCompletionSource(catalog: NonNullable<SqlCompletionSchema["catalog"]>): CompletionSource {
  return (context) => {
    const token = syntaxTree(context.state).resolveInner(context.pos, -1);
    if (/Comment|String/u.test(token.name)) return null;
    const identifier = /^(?:Identifier|QuotedIdentifier|Keyword)$/u.test(token.name);
    const first = identifier ? identifierStart(token) : token;
    if (!first) return null;
    const from = identifier ? first.from : context.pos;
    if (!identifier && token.name !== "." && !context.explicit) return null;
    let previous = identifier ? priorSqlToken(first) : token;
    const parents: string[] = [];
    const qualifierTokens = new Set<number>();
    while (previous.name === ".") {
      const name = priorSqlToken(previous);
      if (!/^(?:Identifier|QuotedIdentifier)$/u.test(name.name)) return null;
      const start = identifierStart(name);
      const value = queryIdentifier(context.state, name);
      if (!start || value === null) return null;
      parents.unshift(value);
      for (let part: SqlToken = name;; part = priorSqlToken(part)) {
        qualifierTokens.add(part.from);
        if (part.from === start.from) break;
      }
      previous = priorSqlToken(start);
    }
    // A bare alias/CTE may shadow a schema. When the simple SQL syntax tree
    // cannot prove which scope it is, withhold catalog children.
    if (parents.length > 0) {
      let statement: SqlToken | null = token;
      while (statement && statement.name !== "Statement") statement = statement.parent;
      let shadowed = false;
      statement?.cursor().iterate((node) => {
        if (/^(?:Identifier|QuotedIdentifier)$/u.test(node.name)
          && node.node.parent?.name !== "CompositeIdentifier"
          && !qualifierTokens.has(node.from)
          && queryIdentifier(context.state, node.node) === parents[0]) shadowed = true;
      });
      if (shadowed) return null;
    }
    let names: readonly string[];
    if (parents.length === 0) {
      names = catalog.tables.map((table) => table.relation.schema);
    } else if (parents.length === 1) {
      const matching = catalog.tables.filter((table) => table.relation.schema === parents[0]);
      if (matching.length === 0) return null;
      names = matching.map((table) => table.relation.table);
    } else {
      const table = catalog.tables.find((table) => table.relation.schema === parents[0]
        && table.relation.table === parents[1]);
      if (!table) return null;
      const prefix = parents.slice(2);
      names = table.columns.filter((column) => column.segments.length > prefix.length
        && prefix.every((segment, index) => column.segments[index] === segment))
        .map((column) => column.segments[prefix.length]!);
    }
    const closingQuote = identifier && token.name === "QuotedIdentifier"
      && context.state.sliceDoc(context.pos, context.pos + 1) === '"';
    return {
      from,
      ...(closingQuote ? { to: context.pos + 1 } : {}),
      options: [...new Set(names)].map((label) => ({ label, type: "variable", apply: quoteQueryIdentifier(label) })),
    };
  };
}

/** What accepting an option writes, or `null` when an apply function decides. */
function writtenText(option: Completion): string | null {
  if (typeof option.apply === "function") return null;
  return option.apply ?? option.label;
}

const QUOTED = /^"(.*)"$/su;

/**
 * Whether accepting an option would leave the typed word as it is: it writes
 * that word — a keyword or an unquoted name ignoring case, as SQL reads them;
 * a quoted name exactly.
 */
function writesWordAsTyped(option: Completion, typed: string): boolean {
  const written = writtenText(option);
  if (written === null) return false;
  if (written === typed) return true;
  return !/["`[\]]/u.test(written) && written.toLowerCase() === typed.toLowerCase();
}

/**
 * An option that goes on from what is typed before the caret: `DESCRIBE`
 * from `DESC`, `"Fare_Amount"` from `"Fare` (closing quote not counted).
 */
function continuesWord(option: Completion, before: string): boolean {
  return option.label.length > before.length && option.label.toLowerCase().startsWith(before.toLowerCase());
}

/**
 * An option that names the typed word but writes it otherwise: `Open`, a
 * column that must be quoted, offered as `"Open"` where `Open` is typed —
 * unquoted, SQL would read it as `open`.
 */
function rewritesWord(option: Completion, typed: string): boolean {
  return option.label.toLowerCase() === typed.toLowerCase() && writtenText(option) !== typed;
}

/** Every option a source lists, asked explicitly where nothing is typed. */
function everyOption(source: CompletionSource): readonly Completion[] {
  const listed = source(new CompletionContext(EditorState.create(), 0, true));
  return listed !== null && !(listed instanceof Promise) ? listed.options : [];
}

/** The keywords, types and functions the editor completes, folded as SQL reads them. */
let sqlKeywordWords: ReadonlySet<string> | null = null;

function sqlKeywords(): ReadonlySet<string> {
  sqlKeywordWords ??= new Set(everyOption(keywordCompletionSource(PrisenaSQL, true))
    .map((option) => option.label.toLowerCase()));
  return sqlKeywordWords;
}

/**
 * Whether a typed word is finished: typed out in full as a keyword, or as a
 * name of the Session's schema — a table, a column or a member — as SQL reads
 * it, an unquoted name folded to lower case and a quoted one exactly.
 */
export function sqlWordFinished(completion: SqlCompletionSchema): (typed: string) => boolean {
  const names = new Set(completion.catalog ? sqlSchemaNames(completion)
    : sqlSchemaNames(completion).flatMap((name) => name.split(".")));
  return (typed) => {
    const quoted = QUOTED.exec(typed)?.[1];
    if (quoted !== undefined) return names.has(quoted.replaceAll('""', '"'));
    const folded = typed.toLowerCase();
    return folded !== "" && (sqlKeywords().has(folded) || names.has(folded));
  };
}

function stillValid(validFor: CompletionResult["validFor"], state: EditorState, from: number, to: number): boolean {
  if (!validFor) return false;
  const text = state.sliceDoc(from, to);
  if (typeof validFor === "function") return validFor(text, from, to, state);
  const { source, flags } = validFor;
  return new RegExp(`${source.startsWith("^") ? "" : "^"}(?:${source})${source.endsWith("$") ? "" : "$"}`, flags).test(text);
}

/**
 * One source's result without the options that would leave the typed word
 * as it is and, once the word is finished, without those that neither go on
 * from it nor write it otherwise; narrowed again as the reader types on while
 * the result still holds, where CodeMirror would otherwise reuse its options
 * as they were. A request made explicitly (Ctrl-Space) keeps every option
 * but the word as typed, for as long as its result holds.
 */
function narrowedResult(
  original: CompletionResult,
  finished: (typed: string) => boolean,
  explicit: boolean,
  state: EditorState,
  span: { readonly from: number; readonly to: number; readonly caret: number },
): CompletionResult {
  const { from, to, caret } = span;
  // The word as completion replaces it, a closing quote after the caret
  // included, and the part of it typed before the caret.
  const typed = state.sliceDoc(from, to);
  const before = state.sliceDoc(from, Math.min(caret, to));
  const done = !explicit && finished(typed);
  return {
    ...original,
    from,
    to: original.to === undefined ? undefined : to,
    options: original.options.filter((option) => (
      !writesWordAsTyped(option, typed)
      && (!done || continuesWord(option, before) || rewritesWord(option, typed))
    )),
    validFor: undefined,
    update: (_current, nextFrom, nextTo, context) => (
      stillValid(original.validFor, context.state, nextFrom, nextTo)
        ? narrowedResult(original, finished, explicit, context.state, { from: nextFrom, to: nextTo, caret: context.pos })
        : null
    ),
  };
}

/**
 * A completion source that never keeps the list open on a word as it is
 * already typed (the owner's decision of 2026-10-18 on #658). It never offers
 * the typed word itself, and a finished word (`sqlWordFinished`) offers only
 * what goes on from it or writes it otherwise: CodeMirror's matching keeps
 * any option holding the word's letters in order, so `data` in
 * `SELECT * FROM data` would otherwise keep `CURRENT_DEFAULT_TRANSFORM_GROUP`
 * open, and `ASC` a `passenger_count`. `DESC` still offers `DESCRIBE`, `Open`
 * a column's `"Open"`, `"Fare` a `"Fare_Amount"`; a half-typed `d` keeps
 * every option it had, and Ctrl-Space every option but the word as typed.
 * Every source of the editor is wrapped: the schema's, the keywords' and the
 * draft's own words.
 */
export function withoutWordAsTyped(
  source: CompletionSource,
  finished: (typed: string) => boolean = () => false,
): CompletionSource {
  return (context) => {
    const narrow = (result: CompletionResult | null) => (
      result && narrowedResult(result, finished, context.explicit, context.state, {
        from: result.from, to: result.to ?? context.pos, caret: context.pos,
      })
    );
    const result = source(context);
    return result instanceof Promise ? result.then(narrow) : narrow(result);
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
  const finished = sqlWordFinished(completion);
  const documentCompletionSource: CompletionSource = ifNotIn(
    ["String", "LineComment", "BlockComment"],
    (context) => {
      const word = context.matchBefore(/[\p{L}\p{N}_$]*$/u);
      if (!context.explicit && (!word || word.from === word.to)) return null;
      return {
        from: word?.from ?? context.pos,
        options: sqlDocumentCompletions(context.state.doc.toString(), schemaNames),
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
      ].map((source) => withoutWordAsTyped(source, finished)),
    }),
    syntaxHighlighting(vscodeSqlHighlightStyle),
    sql(sqlConfig),
    keymap.of([...sqlEditorKeymap]),
    placeholder(completion.catalog ? catalogDefaultQuery(completion.catalog) : "SELECT * FROM data LIMIT 100"),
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
