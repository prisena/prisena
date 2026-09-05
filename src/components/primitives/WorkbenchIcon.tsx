import { SEMANTIC_MARK_BY_ID } from "../../generated/semanticMarks";

export type WorkbenchIconName =
  | "arrow"
  | "check"
  | "clearAll"
  | "close"
  | "chevron"
  | "filter"
  | "chevronDown"
  | "chevronLeft"
  | "columns"
  | "connections"
  | "generator"
  | "duplicate"
  | "error"
  | "evidence"
  | "explorer"
  | "folder"
  | "folderOpen"
  | "bottomPanel"
  | "introspect"
  | "columnChunk"
  | "dataFile"
  | "manifest"
  | "maximize"
  | "more"
  | "move"
  | "navigate"
  | "outline"
  | "orc"
  | "avro"
  | "csv"
  | "page"
  | "pageData"
  | "pageDictionary"
  | "pageIndex"
  | "pageUnknown"
  | "pageDataV1"
  | "pageDataV2"
  | "streamPresent"
  | "streamData"
  | "streamLength"
  | "streamDictionaryData"
  | "streamDictionaryCount"
  | "streamSecondary"
  | "streamRowIndex"
  | "streamBloomFilter"
  | "streamBloomFilterUtf8"
  | "paimon"
  | "iceberg"
  | "delta"
  | "hudi"
  | "panelAlignCenter"
  | "panelAlignJustify"
  | "panelAlignLeft"
  | "panelAlignRight"
  | "parquet"
  | "plan"
  | "preview"
  | "query"
  | "refresh"
  | "range"
  | "restore"
  | "results"
  | "root"
  | "rowGroup"
  | "run"
  | "schema"
  | "search"
  | "settings"
  | "snapshot"
  | "customizeLayout"
  | "primarySidebar"
  | "secondarySidebar"
  | "split";

const codiconByName: Partial<Record<WorkbenchIconName, string>> = {
  arrow: "symbol-array",
  check: "check",
  chevron: "chevron-right",
  chevronDown: "chevron-down",
  chevronLeft: "chevron-left",
  clearAll: "clear-all",
  close: "close",
  columns: "split-horizontal",
  filter: "filter",
  connections: "plug",
  generator: "database",
  duplicate: "copy",
  bottomPanel: "layout-panel",
  columnChunk: "symbol-field",
  dataFile: "file-binary",
  evidence: "output",
  error: "error-small",
  explorer: "files",
  folder: "folder",
  folderOpen: "folder-opened",
  manifest: "list-unordered",
  introspect: "inspect",
  maximize: "screen-full",
  more: "more",
  move: "arrow-swap",
  navigate: "arrow-right",
  outline: "list-tree",
  page: "file-binary",
  pageData: "file-binary",
  pageDictionary: "symbol-key",
  pageIndex: "list-ordered",
  pageUnknown: "question",
  panelAlignCenter: "layout-panel-center",
  panelAlignJustify: "layout-panel-justify",
  panelAlignLeft: "layout-panel-left",
  panelAlignRight: "layout-panel-right",
  plan: "type-hierarchy",
  preview: "preview",
  query: "search",
  refresh: "refresh",
  range: "list-ordered",
  restore: "screen-normal",
  results: "table",
  root: "folder-opened",
  rowGroup: "table",
  run: "run",
  schema: "symbol-structure",
  search: "search",
  settings: "settings-gear",
  snapshot: "history",
  customizeLayout: "layout",
  primarySidebar: "layout-sidebar-left",
  secondarySidebar: "layout-sidebar-right",
  split: "split-horizontal",
};

/**
 * Prisena's narrow adapter over the pinned VS Code 1.132 Codicons package.
 * Product-specific target glyphs remain local because Codicons has no
 * Parquet or Paimon identity. Shell callers never depend on Codicon classes.
 */
/**
 * Which compiled mark each semantic icon name draws.
 *
 * ADR-0098 keeps ADR-0032's `WorkbenchIcon` seam in force and withholds
 * authorization for a repository-wide caller migration, so all 111 call sites
 * are untouched and still ask for a name. What changed is where the geometry
 * behind that name comes from: the registry, rather than a copy of it.
 *
 * The copy was real and it was recent. Adopting the Target marks put the framed
 * mnemonic in this file while the same drawing sat under
 * `design/icon-system/marks/target/`, with nothing checking the two agreed —
 * the drift the registry exists to prevent, recreated one commit after building
 * the thing that prevents it.
 *
 * A name absent from this map keeps its own drawing. That is not the implicit
 * fallback ADR-0098 forbids: those names are Shell chrome — arrows, panels,
 * folders — and the registry makes no claim about them.
 */
const SEMANTIC_MARK_ID: Partial<Record<WorkbenchIconName, string>> = {
  parquet: "target.apache-parquet",
  orc: "target.apache-orc",
  avro: "target.apache-avro",
  csv: "target.csv",
  paimon: "target.apache-paimon",
  iceberg: "target.apache-iceberg",
  delta: "target.delta-lake",
  hudi: "target.apache-hudi",

  // Structure. Three of these had no drawing of their own before: both Data
  // Page revisions shared one icon, and ORC's nine Stream kinds were drawn by
  // four Parquet Page icons — a cross-format borrow ADR-0103 rules out and a
  // within-format collapse it also rules out.
  rowGroup: "structure.row-group",
  columnChunk: "structure.column-chunk",
  dataFile: "structure.data-file",
  manifest: "structure.manifest-artifact",
  snapshot: "structure.history",
  pageDictionary: "structure.dictionary-page",
  pageDataV1: "structure.data-page-v1",
  pageDataV2: "structure.data-page-v2",
  pageIndex: "structure.page-index",
  pageUnknown: "structure.unknown-page",
  streamPresent: "structure.stream-present",
  streamData: "structure.stream-data",
  streamLength: "structure.stream-length",
  streamDictionaryData: "structure.stream-dictionary-data",
  streamDictionaryCount: "structure.stream-dictionary-count",
  streamSecondary: "structure.stream-secondary",
  streamRowIndex: "structure.stream-row-index",
  streamBloomFilter: "structure.stream-bloom-filter",
  streamBloomFilterUtf8: "structure.stream-bloom-filter-utf8",
};

/**
 * A compiled drawing, rendered at the seam.
 *
 * The markup is injected because the catalog stores SVG, which is what an
 * optically authored source graph should store. It is not arbitrary: the
 * compiler refuses to publish a rendition containing a script element, an event
 * handler, an external reference or an entity declaration, and that rule was
 * verified by putting a script tag in a source file and watching the build stop.
 * Every string reaching here passed that gate at build time and is a constant in
 * the bundle.
 */
function CompiledMark({ id, name }: { id: string; name: WorkbenchIconName }) {
  const mark = SEMANTIC_MARK_BY_ID[id];
  const rendition = mark?.renditions.standard;

  if (rendition?.kind === "provider" && rendition.provider === "codicon") {
    return <span className={`workbench-icon codicon codicon-${rendition.name}`} aria-hidden="true" />;
  }
  if (rendition?.kind !== "authored") {
    // The registry named a mark this seam cannot draw, which is a build-time
    // mistake surfacing at runtime. Draw nothing rather than something wrong.
    return null;
  }
  return (
    <svg
      className={`workbench-icon workbench-icon--${name}`}
      viewBox="0 0 16 16"
      aria-hidden="true"
      focusable="false"
      dangerouslySetInnerHTML={{
        __html: rendition.svg.replace(/^<svg[^>]*>/, "").replace(/<\/svg>$/, ""),
      }}
    />
  );
}

export function WorkbenchIcon({ name }: { name: WorkbenchIconName }) {
  const markId = SEMANTIC_MARK_ID[name];
  if (markId) return <CompiledMark id={markId} name={name} />;

  const codicon = codiconByName[name];
  if (codicon) {
    return (
      <span
        className={`workbench-icon codicon codicon-${codicon}`}
        aria-hidden="true"
      />
    );
  }

  return (
    <svg
      className={`workbench-icon workbench-icon--${name}`}
      viewBox="0 0 16 16"
      aria-hidden="true"
      focusable="false"
    >
      <g fill="none" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" strokeWidth="1.25">
        {/* A bare document, deliberately without an interior pattern. This
            branch used to be Parquet's drawing, so any name missing from
            `codiconByName` and from the registry rendered as a Parquet file
            rather than as something unrecognised. */}
        <path d="M4 2.5h5l3 3v8H4zM9 2.5v3h3" />
      </g>
    </svg>
  );
}
