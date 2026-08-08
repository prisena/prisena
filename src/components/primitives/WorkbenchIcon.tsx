export type WorkbenchIconName =
  | "close"
  | "chevron"
  | "error"
  | "evidence"
  | "explorer"
  | "bottomPanel"
  | "columnChunk"
  | "dataFile"
  | "manifest"
  | "more"
  | "move"
  | "navigate"
  | "outline"
  | "page"
  | "paimon"
  | "parquet"
  | "query"
  | "refresh"
  | "results"
  | "root"
  | "rowGroup"
  | "run"
  | "schema"
  | "search"
  | "primarySidebar"
  | "secondarySidebar"
  | "split";

const codiconByName: Partial<Record<WorkbenchIconName, string>> = {
  chevron: "chevron-right",
  close: "close",
  bottomPanel: "layout-panel",
  columnChunk: "symbol-field",
  dataFile: "file-binary",
  evidence: "output",
  error: "error-small",
  explorer: "files",
  manifest: "list-unordered",
  more: "more",
  move: "arrow-swap",
  navigate: "arrow-right",
  outline: "list-tree",
  page: "file-binary",
  query: "search",
  refresh: "refresh",
  results: "table",
  root: "folder-opened",
  rowGroup: "table",
  run: "run",
  schema: "symbol-structure",
  search: "search",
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
        {name === "paimon" ? (
          <>
            <rect x="2.5" y="2.5" width="11" height="11" rx="1" />
            <path d="M2.5 8h11M8 2.5v11" />
          </>
        ) : (
          <>
            <path d="M4 2.5h5l3 3v8H4zM9 2.5v3h3" />
            <path d="M6.5 8v3.2M9.5 8v3.2" />
          </>
        )}
      </g>
    </svg>
  );
}
