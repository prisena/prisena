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
 * The eight shipping formats and the two letters that carry each one.
 *
 * ADR-0088 and ADR-0089: colour alone does not separate the targets — strip the
 * hue and the old document-with-a-pattern drawings are one shape — so identity
 * is carried by a mnemonic, and the mark is a frame around it rather than a
 * filled block, because a column of filled blocks is heavier than a tree can
 * take. The geometry is `DecidedTargetMark` at size 16, which is the viewBox
 * every WorkbenchIcon draws in; the proportions hold at the 13 to 42px the
 * surfaces actually render.
 *
 * The frame is dropped below 13px under ADR-0090's compact-12 profile. No
 * surface here renders a target that small — the status bar's 13px box is the
 * smallest — so that rendition is not reached and is deliberately not
 * approximated. A surface that starts drawing one at 12px needs the bare-letter
 * form, not this one scaled down.
 */
const TARGET_MNEMONIC: Partial<Record<WorkbenchIconName, string>> = {
  parquet: "PQ",
  orc: "OR",
  avro: "AV",
  csv: "CS",
  paimon: "PM",
  iceberg: "IB",
  delta: "DL",
  hudi: "HU",
};

/** Frame and letters both take the identity colour, which arrives as currentColor. */
function TargetMnemonic({ mnemonic }: { mnemonic: string }) {
  return (
    <>
      <rect x="0.6" y="0.6" width="14.8" height="14.8" rx="3.52" strokeWidth="1.2" />
      <text
        x="8"
        y="8"
        fill="currentColor"
        stroke="none"
        fontFamily="ui-monospace, SFMono-Regular, Menlo, monospace"
        fontSize="10.13"
        fontWeight={700}
        letterSpacing="-0.06em"
        textAnchor="middle"
        dominantBaseline="central"
      >
        {mnemonic}
      </text>
    </>
  );
}

export function WorkbenchIcon({ name }: { name: WorkbenchIconName }) {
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
        {TARGET_MNEMONIC[name] ? (
          <TargetMnemonic mnemonic={TARGET_MNEMONIC[name]} />
        ) : (
          // A bare document, deliberately without an interior pattern. This
          // branch used to be Parquet's drawing, so any name missing from
          // `codiconByName` and from the cases above rendered as a Parquet file
          // rather than as something unrecognised.
          <path d="M4 2.5h5l3 3v8H4zM9 2.5v3h3" />
        )}
      </g>
    </svg>
  );
}
