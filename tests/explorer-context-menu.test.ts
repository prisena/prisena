import { expect, test } from "bun:test";
import { messages as en } from "../src/i18n";
import type { MessageKey } from "../src/i18n";
import type { WorkspaceRootBinding } from "../src/types";
import type { ContextMenuAction, ContextMenuEntry } from "../src/components/overlays/contextMenuModel";
import { explorerRootContextMenuEntries } from "../src/components/explorer/explorerContextMenu";

const t = (key: MessageKey) => en[key];
const root: WorkspaceRootBinding = {
  rootId: "opaque-root", kind: "localDirectory", displayName: "Data", displayPath: "/Data",
  removing: false,
};
const actions = (entries: ContextMenuEntry[]) => entries.filter((entry): entry is ContextMenuAction => entry.kind === "action");
function action(entries: ContextMenuEntry[], id: string) {
  const found = actions(entries).find(entry => entry.id === id);
  if (!found) throw Error(`Missing ${id}`);
  return found;
}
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
  expect(action(make({ ...root, removing: true }), "explorer.refreshRoot").enabled).toBe(false);
  expect(action(make({ ...root, removing: true }), "explorer.closeFolder").enabled).toBe(false);
});
