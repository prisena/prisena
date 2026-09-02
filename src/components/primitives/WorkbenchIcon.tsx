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
        {name === "hudi" ? (
          <><path d="M3 4h10M3 8h10M3 12h10"/><circle cx="6" cy="4" r="1"/><circle cx="10" cy="8" r="1"/><circle cx="7" cy="12" r="1"/></>
        ) : name === "delta" ? (
          <><path d="M8 2 14 13H2z" /><path d="M5 10h6" /></>
        ) : name === "iceberg" ? (
          <>
            <path d="M8 1.8 13.3 5v6L8 14.2 2.7 11V5z" />
            <path d="m2.7 5 5.3 3.2L13.3 5M8 8.2v6" />
          </>
        ) : name === "paimon" ? (
          <>
            <rect x="2.5" y="2.5" width="11" height="11" rx="1" />
            <path d="M2.5 8h11M8 2.5v11" />
          </>
        ) : name === "orc" ? (
          <>
            <path d="M4 2.5h5l3 3v8H4zM9 2.5v3h3" />
            <path d="M6 7.5h4M6 9.5h4M6 11.5h4" />
          </>
        ) : name === "avro" ? (
          <>
            <path d="M4 2.5h5l3 3v8H4zM9 2.5v3h3" />
            <rect x="6" y="7.5" width="1.5" height="1.5" />
            <rect x="8.5" y="7.5" width="1.5" height="1.5" />
            <rect x="6" y="10.5" width="4" height="1.5" />
          </>
        ) : name === "csv" ? (
          <>
            <path d="M4 2.5h5l3 3v8H4zM9 2.5v3h3" />
            <path d="M6 7.5h4v4H6zM8 7.5v4M6 9.5h4" />
          </>
        ) : name === "parquet" ? (
          <>
            <path d="M4 2.5h5l3 3v8H4zM9 2.5v3h3" />
            <path d="M6.5 8v3.2M9.5 8v3.2" />
          </>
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
