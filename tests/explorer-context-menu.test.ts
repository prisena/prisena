import { expect, test } from "bun:test";
import { messages as en } from "../src/i18n";
import type { MessageKey } from "../src/i18n";
import type { WorkspaceEntryBinding, WorkspaceRootBinding } from "../src/types";
import type { ContextMenuAction, ContextMenuEntry } from "../src/components/overlays/contextMenuModel";
import { entryFullPath, explorerEntryContextMenuEntries, explorerRootContextMenuEntries } from "../src/components/explorer/explorerContextMenu";

const t = (key: MessageKey) => en[key];
const collection = { status: "loaded" as const, items: [], truncated: false, error: null };
const file: WorkspaceEntryBinding = {
  entryId: "opaque-file", name: "orders.parquet", relativeDisplayPath: "sales/orders.parquet",
  structuralKind: "file", recognition: { status: "candidate", targetKind: "parquet" }, children: null,
};
const root: WorkspaceRootBinding = {
  rootId: "opaque-root", kind: "localDirectory", displayName: "Data", displayPath: "/Data",
  removing: false, entries: collection,
};
const actions = (entries: ContextMenuEntry[]) => entries.filter((entry): entry is ContextMenuAction => entry.kind === "action");
function action(entries: ContextMenuEntry[], id: string) {
  const found = actions(entries).find(entry => entry.id === id);
  if (!found) throw Error(`Missing ${id}`);
  return found;
}
function entryMenu(entry = file, unavailable = false) {
  const calls: unknown[][] = [];
  const entries = explorerEntryContextMenuEntries({
    entry, rootDisplayPath: root.displayPath, unavailable, expanded: false,
    onActivate: (...args) => calls.push(args), onToggle: () => calls.push(["toggle"]),
    onRefresh: () => calls.push(["refresh"]), copyText: text => calls.push([text]), t,
  });
  return { entries, calls };
}

test("right-click only constructs a menu; file actions retain the exact opaque reference and Open mode", () => {
  const { entries, calls } = entryMenu();
  expect(calls).toEqual([]);
  for (const id of ["explorer.open", "explorer.openFresh", "explorer.openToSide"]) action(entries, id).run();
  expect(calls).toEqual([["opaque-file", "focusOrOpen"], ["opaque-file", "fresh"], ["opaque-file", "fresh", true]]);
});

test("Query Current File carries a fixed query intent through the source's own Open command", () => {
  const { entries, calls } = entryMenu();
  const query = action(entries, "explorer.queryAll");
  expect(query.label).toBe("Query Current File");
  expect(calls).toEqual([]);
  query.run();
  expect(calls).toEqual([["opaque-file", "focusOrOpen", false, "selectAll"]]);
  expect(action(entryMenu(file, true).entries, "explorer.queryAll").enabled).toBe(false);
  const busy = explorerEntryContextMenuEntries({
    entry: file, rootDisplayPath: "/Data", unavailable: false, queryBusy: true, expanded: false,
    onActivate() {}, onToggle() {}, onRefresh() {}, copyText() {}, t,
  });
  expect(action(busy, "explorer.queryAll").enabled).toBe(false);
  expect(action(busy, "explorer.open").enabled).toBe(true);
});

test("a directory offers disclosure and refresh but never an Open", () => {
  const directory: WorkspaceEntryBinding = { ...file, structuralKind: "directory", children: collection, recognition: { status: "notTarget" } };
  const plain = entryMenu(directory);
  expect(actions(plain.entries).map(a => a.id)).not.toContain("explorer.open");
  expect(plain.calls).toEqual([]);
  action(plain.entries, "explorer.toggleDirectory").run();
  action(plain.entries, "explorer.refreshDirectory").run();
  expect(plain.calls).toEqual([["toggle"], ["refresh"]]);
  // Every selected format is a single-file target, so even a directory that
  // recognition named a candidate keeps only its disclosure actions.
  const candidate = entryMenu({ ...directory, recognition: { status: "candidate", targetKind: "parquet" } });
  expect(actions(candidate.entries).map(a => a.id)).not.toContain("explorer.open");
  expect(action(candidate.entries, "explorer.toggleDirectory").enabled).toBe(true);
});

test("stale/removing entries disable I/O but keep display-path copying", () => {
  const { entries, calls } = entryMenu(file, true);
  for (const id of ["explorer.open", "explorer.openFresh", "explorer.openToSide"]) expect(action(entries, id).enabled).toBe(false);
  for (const id of ["explorer.copyPath", "explorer.copyRelativePath", "explorer.copyName"]) action(entries, id).run();
  expect(calls).toEqual([["/Data/sales/orders.parquet"], ["sales/orders.parquet"], ["orders.parquet"]]);
  expect(entryFullPath("/", file)).toBe("/sales/orders.parquet");
  expect(entryFullPath("s3://bucket/prefix/", file)).toBe("s3://bucket/prefix/sales/orders.parquet");
});

test("unrecognized files never gain an Open command; loading directories cannot be refreshed twice", () => {
  for (const recognition of [{ status: "checking" }, { status: "notTarget" }, { status: "unavailable", code: "offline", retryable: true }] as const) {
    expect(actions(entryMenu({ ...file, recognition }).entries).map(a => a.id)).toEqual([
      "explorer.copyPath", "explorer.copyRelativePath", "explorer.copyName",
    ]);
  }
  const directory = { ...file, structuralKind: "directory" as const, children: { ...collection, status: "loading" as const } };
  expect(action(entryMenu(directory).entries, "explorer.refreshDirectory").enabled).toBe(false);
});

test("empty-space menus open folders; Root menus only close discovery and gate busy actions", () => {
  const calls: string[] = [];
  const make = (value: WorkspaceRootBinding | null) => explorerRootContextMenuEntries({
    root: value, rootSelectionInFlight: false, canCollapse: true,
    onAddRoot: () => calls.push("add"), onOpenConnection: () => calls.push("connection"),
    onRefresh: () => calls.push("refresh"), onCollapseAll: () => calls.push("collapse"),
    onRemoveRoot: () => calls.push("close-discovery"), copyText: text => calls.push(text), t,
  });
  expect(actions(make(null)).map(a => a.id)).toEqual(["explorer.openFolder", "explorer.openConnection"]);
  expect(calls).toEqual([]);
  action(make(root), "explorer.closeFolder").run();
  expect(calls).toEqual(["close-discovery"]);
  expect(action(make({ ...root, entries: { ...collection, status: "loading" } }), "explorer.refreshRoot").enabled).toBe(false);
  expect(action(make({ ...root, removing: true }), "explorer.closeFolder").enabled).toBe(false);
});
