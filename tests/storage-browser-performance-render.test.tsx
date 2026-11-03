import { expect, spyOn, test } from "bun:test";
import { act } from "react";
import { ContextMenuProvider } from "../src/components/overlays/ContextMenu";
import { StorageBrowserRootSection } from "../src/components/explorer/StorageBrowserTree";
import { I18nProvider } from "../src/i18n";
import { storageBrowserFirstWindowPerformance } from "../src/performance/storageBrowserPerformance";
import { createStorageBrowserController, STORAGE_BROWSER_ROOT } from "../src/workbench/useStorageBrowser";
import type { WorkspaceRootBinding } from "../src/types";
import { complete, entry, event } from "./workspace-browser-fixtures";
import { scriptedPort, settle } from "./workspace-browser-port";
import { mountReactDom } from "./reactDomFixture";

const ROOT: WorkspaceRootBinding = {
  kind: "objectStore", rootId: "root-1", displayName: "Fixture", displayPath: "s3://fixture/",
  removing: false, entries: { status: "idle", items: [], truncated: false, error: null },
};

test("only a same-view, positive viewport with real visible entry rows commits; collapse releases it", async () => {
  const native = scriptedPort();
  const controller = createStorageBrowserController({ port: native.port, rootId: ROOT.rootId, windowRows: 50 });
  controller.start(); await settle();
  native.emit(event("lease-1", 1, 1, complete([entry("a", "visible.parquet")]))); await settle();
  const committed = controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)!.projection!.view!;
  let resize: (() => void) | undefined, cleanups = 0;
  const commits: Array<{ view: object; visible: boolean; text: string | null | undefined }> = [];
  class MeasuredResizeObserver {
    constructor(update: () => void) { resize = update; }
    observe() {} disconnect() {}
  }
  const probe = spyOn(storageBrowserFirstWindowPerformance, "committed").mockImplementation((view, visible) => {
    commits.push({ view, visible, text: document.querySelector('[data-storage-row-index="0"]')?.textContent });
    return () => { cleanups += 1; };
  });
  const render = (expanded = true) => <I18nProvider><ContextMenuProvider><StorageBrowserRootSection
    root={ROOT} browser={{ ...controller, snapshot: controller.getSnapshot() }} expanded={expanded}
    presentation={{ scrollTop: 0, activeRowKey: null, setScrollTop() {}, setActiveRowKey() {}, setAnnouncement() {} }}
    onToggle={() => {}} onRemove={() => {}} /></ContextMenuProvider></I18nProvider>;
  const dom = await mountReactDom(render(), { ResizeObserver: MeasuredResizeObserver });
  try {
    expect(probe).not.toHaveBeenCalled(); // happy-dom's zero-layout viewport is not a visible window.
    const viewport = dom.container.querySelector('[role="tree"]')!;
    Object.defineProperty(viewport, "clientHeight", { configurable: true, value: 80 });
    await act(async () => { resize?.(); });
    expect(probe).toHaveBeenCalledTimes(1);
    expect(commits).toEqual([{ view: committed, visible: true, text: expect.stringContaining("visible.parquet") }]);
    await dom.update(render(false));
    expect(cleanups).toBe(1);
    expect(dom.container.querySelector('[role="tree"]')).toBeNull();
    probe.mockImplementation(() => { throw Error("diagnostic unavailable"); });
    await dom.update(render());
    const newViewport = dom.container.querySelector('[role="tree"]')!;
    Object.defineProperty(newViewport, "clientHeight", { configurable: true, value: 80 });
    await act(async () => { resize?.(); });
    expect(dom.container.textContent).toContain("visible.parquet");
  } finally { probe.mockRestore(); await dom.dispose(); controller.dispose(); }
});
