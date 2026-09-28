import type { DocumentTreeTableExpansion, DocumentTreeTableRow, DocumentValue } from "../../types";

/**
 * The disclosure, filter and keyboard rules of one `treeTable` block, as pure
 * functions over its rows (ADR-0155 decision 5).
 *
 * The rows arrive in tree order, a parent before its children, which the
 * decoder has proven. The Workbench keeps two facts per table: which groups
 * are expanded and what the filter says. A row is shown when every ancestor
 * is expanded; while a filter is active only the rows whose words match it
 * and their ancestors are candidates, and the ancestors of every match open
 * so each match shows. Clearing the filter restores the expansion it began
 * from. Sorting is the table's own (`hierarchicalSort` keeps each subtree
 * together), so nothing here orders rows. Nothing here reads a Session.
 */

/** What the reader has done to one tree-table. */
export interface TreeTableState {
  readonly expanded: ReadonlySet<string>;
  /** The filter as typed; blank means none. */
  readonly filter: string;
  /** The expansion the filter began from, restored when it clears. */
  readonly saved: ReadonlySet<string> | null;
}

/** One tree-table's rows, indexed once. */
export interface TreeTableIndex {
  readonly rows: readonly DocumentTreeTableRow[];
  readonly byId: ReadonlyMap<string, DocumentTreeTableRow>;
  /** Each group's children, in tree order. */
  readonly children: ReadonlyMap<string, readonly DocumentTreeTableRow[]>;
}

export type TreeTableAction =
  | { readonly type: "toggle"; readonly id: string }
  | { readonly type: "expand"; readonly id: string }
  | { readonly type: "collapse"; readonly id: string }
  | { readonly type: "expandAll" }
  | { readonly type: "collapseAll" }
  | { readonly type: "filter"; readonly text: string };

export function indexTreeTable(rows: readonly DocumentTreeTableRow[]): TreeTableIndex {
  const byId = new Map<string, DocumentTreeTableRow>();
  const children = new Map<string, DocumentTreeTableRow[]>();
  for (const row of rows) {
    byId.set(row.id, row);
    if (row.parentId === undefined) continue;
    const siblings = children.get(row.parentId);
    if (siblings) siblings.push(row);
    else children.set(row.parentId, [row]);
  }
  return { rows, byId, children };
}

/** Whether a row has children. */
export function treeTableIsGroup(index: TreeTableIndex, id: string): boolean {
  return index.children.has(id);
}

/** Every group of the table. */
export function treeTableGroups(index: TreeTableIndex): ReadonlySet<string> {
  return new Set(index.children.keys());
}

/** The groups a block's `expanded` opens: all, those at a depth or above, or none. */
export function initialTreeTableState(index: TreeTableIndex, expansion: DocumentTreeTableExpansion): TreeTableState {
  const groups = [...index.children.keys()];
  const expanded = expansion.kind === "all"
    ? groups
    : expansion.kind === "depth"
      ? groups.filter((id) => (index.byId.get(id)?.depth ?? Number.POSITIVE_INFINITY) <= expansion.depth)
      : [];
  return { expanded: new Set(expanded), filter: "", saved: null };
}

/** The words one value offers the filter: text, labels and list items; never numbers. */
function valueWords(value: DocumentValue): readonly string[] {
  switch (value.kind) {
    case "text":
    case "path":
    case "revision":
      return [value.value];
    case "link":
      return [value.label];
    case "list":
      return value.items.flatMap(valueWords);
    default:
      return [];
  }
}

/** The words of one row the filter matches against: its first cell and every text cell. */
export function treeTableRowWords(row: DocumentTreeTableRow): readonly string[] {
  return row.cells.flatMap(valueWords);
}

function normalize(text: string): string {
  return text.trim().toLocaleLowerCase();
}

/** The rows whose words contain the filter, case-insensitively; none for a blank filter. */
export function treeTableMatches(index: TreeTableIndex, filter: string): ReadonlySet<string> {
  const needle = normalize(filter);
  if (needle === "") return new Set();
  return new Set(index.rows
    .filter((row) => treeTableRowWords(row).some((word) => word.toLocaleLowerCase().includes(needle)))
    .map((row) => row.id));
}

/** The ancestors of `ids`, nearest first per row, without the rows themselves. */
export function treeTableAncestors(index: TreeTableIndex, ids: Iterable<string>): ReadonlySet<string> {
  const ancestors = new Set<string>();
  for (const id of ids) {
    let parent = index.byId.get(id)?.parentId;
    while (parent !== undefined && !ancestors.has(parent)) {
      ancestors.add(parent);
      parent = index.byId.get(parent)?.parentId;
    }
  }
  return ancestors;
}

function filtering(state: TreeTableState): boolean {
  return normalize(state.filter) !== "";
}

export function reduceTreeTable(state: TreeTableState, action: TreeTableAction, index: TreeTableIndex): TreeTableState {
  const withExpanded = (expanded: ReadonlySet<string>): TreeTableState => ({ ...state, expanded });
  switch (action.type) {
    case "toggle":
    case "expand":
    case "collapse": {
      if (!treeTableIsGroup(index, action.id)) return state;
      const open = action.type === "toggle" ? !state.expanded.has(action.id) : action.type === "expand";
      if (open === state.expanded.has(action.id)) return state;
      const expanded = new Set(state.expanded);
      if (open) expanded.add(action.id);
      else expanded.delete(action.id);
      return withExpanded(expanded);
    }
    case "expandAll":
      return withExpanded(treeTableGroups(index));
    case "collapseAll":
      return withExpanded(new Set());
    case "filter": {
      if (normalize(action.text) === "") {
        return { expanded: state.saved ?? state.expanded, filter: action.text, saved: null };
      }
      const matches = treeTableMatches(index, action.text);
      return {
        expanded: treeTableAncestors(index, matches),
        filter: action.text,
        saved: state.saved ?? state.expanded,
      };
    }
  }
}

/**
 * The rows shown, in tree order: every row whose ancestors are all
 * expanded, and while a filter is active only the matches and their
 * ancestors among them.
 */
export function visibleTreeTableRows(index: TreeTableIndex, state: TreeTableState): readonly DocumentTreeTableRow[] {
  let candidates: ReadonlySet<string> | null = null;
  if (filtering(state)) {
    const matches = treeTableMatches(index, state.filter);
    candidates = new Set([...matches, ...treeTableAncestors(index, matches)]);
  }
  const shown = new Set<string>();
  const rows: DocumentTreeTableRow[] = [];
  for (const row of index.rows) {
    if (candidates !== null && !candidates.has(row.id)) continue;
    // A parent precedes its children, so a shown parent is already known.
    const parentShown = row.parentId === undefined
      || (shown.has(row.parentId) && state.expanded.has(row.parentId));
    if (!parentShown) continue;
    shown.add(row.id);
    rows.push(row);
  }
  return rows;
}

/**
 * What activating a row (Enter, Space, or a click on the row) does: follow
 * its link, else open or close it when it is a group, else nothing.
 */
export function treeTableActivation(index: TreeTableIndex, row: DocumentTreeTableRow): "open" | "toggle" | null {
  if (row.link !== undefined) return "open";
  return treeTableIsGroup(index, row.id) ? "toggle" : null;
}

/** What a key on the focused row asks for. */
export type TreeTableKeyIntent =
  | { readonly kind: "expand"; readonly id: string }
  | { readonly kind: "collapse"; readonly id: string }
  | { readonly kind: "focus"; readonly id: string }
  | null;

/**
 * The treegrid keys a table does not move by itself: Right opens a closed
 * group, or moves into an open one's first shown child; Left closes an open
 * group, or moves to the row's parent.
 */
export function treeTableKeyIntent(
  index: TreeTableIndex,
  state: TreeTableState,
  visible: readonly DocumentTreeTableRow[],
  row: DocumentTreeTableRow,
  key: string,
): TreeTableKeyIntent {
  const group = treeTableIsGroup(index, row.id);
  const open = group && state.expanded.has(row.id);
  if (key === "ArrowRight") {
    if (group && !open) return { kind: "expand", id: row.id };
    if (open) {
      const child = visible.find((candidate) => candidate.parentId === row.id);
      return child ? { kind: "focus", id: child.id } : null;
    }
    return null;
  }
  if (key === "ArrowLeft") {
    if (open) return { kind: "collapse", id: row.id };
    return row.parentId === undefined ? null : { kind: "focus", id: row.parentId };
  }
  return null;
}
