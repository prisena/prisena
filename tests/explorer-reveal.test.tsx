import { afterEach, describe, expect, test } from "bun:test";
import { act } from "react";
import {
  WorkspaceExplorer,
  useWorkspaceExplorerPresentation,
  type ExplorerActiveSource,
} from "../src/components/explorer/WorkspaceExplorer";
import {
  explorerDisclosureKey,
  explorerEntryRowKey,
  planExplorerReveal,
} from "../src/components/explorer/explorerReveal";
import { I18nProvider } from "../src/i18n";
import { centredRevealScrollTop } from "../src/shared/revealScroll";
import type {
  WorkspaceEntryBinding,
  WorkspaceEntryCollectionBinding,
  WorkspaceRootBinding,
} from "../src/types";
import { mountReactDom } from "./reactDomFixture";

const ROOT = "/Users/test/Data";

function file(name: string, relativeDisplayPath: string, entryId = `id:${relativeDisplayPath}`): WorkspaceEntryBinding {
  return {
    entryId, name, relativeDisplayPath, structuralKind: "file",
    recognition: { status: "candidate", targetKind: "parquet" }, children: null,
  };
}

function directory(
  name: string,
  relativeDisplayPath: string,
  children: Partial<WorkspaceEntryCollectionBinding> = {},
): WorkspaceEntryBinding {
  return {
    entryId: `id:${relativeDisplayPath}`, name, relativeDisplayPath, structuralKind: "directory",
    recognition: { status: "notTarget" },
    children: { status: "idle", items: [], truncated: false, error: null, ...children },
  };
}

function rootOf(items: WorkspaceEntryBinding[], entries: Partial<WorkspaceEntryCollectionBinding> = {}): WorkspaceRootBinding {
  return {
    kind: "localDirectory", rootId: "root-1", displayName: "Data", displayPath: ROOT, removing: false,
    entries: { status: "loaded", truncated: false, error: null, items, ...entries },
  };
}

const archiveKey = explorerDisclosureKey("", directory("archive", "archive"));
const yearKey = explorerDisclosureKey(archiveKey, directory("2025", "archive/2025"));
const green = file("green.parquet", "archive/2025/green.parquet");

/** `archive/2025/green.parquet` below a top-level file, listed as far as `depth` directories. */
function nested(depth: 0 | 1 | 2): WorkspaceRootBinding {
  const year = directory("2025", "archive/2025", depth >= 2 ? { status: "loaded", items: [green] } : {});
  const archive = directory("archive", "archive", depth >= 1 ? { status: "loaded", items: [year] } : {});
  return rootOf([file("a.parquet", "a.parquet"), archive]);
}

describe("revealing a source in the Explorer", () => {
  test("finds a listed source and names every directory on its way", () => {
    expect(planExplorerReveal(nested(2), `${ROOT}/archive/2025/green.parquet`)).toEqual({
      kind: "found",
      expand: [archiveKey, yearKey],
      rowKey: explorerEntryRowKey(explorerDisclosureKey(yearKey, green)),
    });
    expect(planExplorerReveal(nested(0), `${ROOT}/a.parquet`)).toEqual({
      kind: "found", expand: [], rowKey: explorerEntryRowKey(explorerDisclosureKey("", file("a.parquet", "a.parquet"))),
    });
  });

  test("waits on a directory whose listing has not arrived, opening it meanwhile", () => {
    expect(planExplorerReveal(nested(0), `${ROOT}/archive/2025/green.parquet`))
      .toEqual({ kind: "waiting", expand: [archiveKey] });
    expect(planExplorerReveal(nested(1), `${ROOT}/archive/2025/green.parquet`))
      .toEqual({ kind: "waiting", expand: [archiveKey, yearKey] });
    expect(planExplorerReveal(rootOf([], { status: "idle" }), `${ROOT}/a.parquet`))
      .toEqual({ kind: "waiting", expand: [] });
    expect(planExplorerReveal(rootOf([], { status: "loading" }), `${ROOT}/a.parquet`))
      .toEqual({ kind: "waiting", expand: [] });
  });

  test("stops at a listing read without it, and never follows a Load more", () => {
    const listed = planExplorerReveal(nested(2), `${ROOT}/archive/2025/blue.parquet`);
    expect(listed).toEqual({ kind: "absent", expand: [archiveKey, yearKey] });
    const failed = rootOf([directory("archive", "archive", { status: "error", error: "denied" })]);
    expect(planExplorerReveal(failed, `${ROOT}/archive/green.parquet`)).toEqual({ kind: "absent", expand: [archiveKey] });
    const paged = rootOf([file("a.parquet", "a.parquet")], { nextCursor: "cursor-2" });
    expect(planExplorerReveal(paged, `${ROOT}/z.parquet`)).toEqual({ kind: "absent", expand: [] });
  });

  test("has nothing to reveal for a source outside the Root, or the Root itself", () => {
    expect(planExplorerReveal(nested(2), "/Users/test/Elsewhere/a.parquet")).toEqual({ kind: "outside" });
    expect(planExplorerReveal(nested(2), "/Users/test/Data2/a.parquet")).toEqual({ kind: "outside" });
    expect(planExplorerReveal(nested(2), ROOT)).toEqual({ kind: "outside" });
  });

  test("matches a Root or directory path written with a trailing slash", () => {
    const slashed = { ...nested(2), displayPath: `${ROOT}/` };
    expect(planExplorerReveal(slashed, `${ROOT}/archive/2025/green.parquet`).kind).toBe("found");
    const remote = rootOf([directory("archive", "archive/", { status: "loaded", items: [file("g.parquet", "archive/g.parquet")] })]);
    expect(planExplorerReveal(remote, `${ROOT}/archive/g.parquet`).kind).toBe("found");
  });
});

describe("the reveal scroll", () => {
  test("leaves a wholly visible item where it is and centres any other", () => {
    expect(centredRevealScrollTop({ top: 44, height: 22 }, { scrollTop: 0, height: 66 })).toBeNull();
    expect(centredRevealScrollTop({ top: 66, height: 22 }, { scrollTop: 0, height: 66 })).toBe(44);
    expect(centredRevealScrollTop({ top: 0, height: 22 }, { scrollTop: 100, height: 66 })).toBe(0);
    expect(centredRevealScrollTop({ top: 220, height: 22 }, { scrollTop: 0, height: 100 })).toBe(181);
    // Partly cut off counts as not in view, at either edge.
    expect(centredRevealScrollTop({ top: 50, height: 22 }, { scrollTop: 0, height: 66 })).toBe(28);
    expect(centredRevealScrollTop({ top: 90, height: 22 }, { scrollTop: 100, height: 66 })).toBe(68);
  });
});

describe("the Explorer follows the active editor", () => {
  const VIEWPORT_HEIGHT = 66;
  const restores: (() => void)[] = [];
  afterEach(() => { while (restores.length > 0) restores.pop()!(); });

  /** happy-dom lays nothing out; give every element the tree's height. */
  function layOut() {
    const prototype = HTMLElement.prototype;
    const previous = Object.getOwnPropertyDescriptor(prototype, "clientHeight");
    Object.defineProperty(prototype, "clientHeight", { configurable: true, get: () => VIEWPORT_HEIGHT });
    restores.push(() => {
      if (previous) Object.defineProperty(prototype, "clientHeight", previous);
      else Reflect.deleteProperty(prototype, "clientHeight");
    });
  }

  async function mount() {
    const loads: [string, string | undefined][] = [];
    const onLoadEntries = async (rootId: string, parentEntryId?: string) => { loads.push([rootId, parentEntryId]); };
    function Explorer({ root, activeSource }: { root: WorkspaceRootBinding; activeSource: ExplorerActiveSource | null }) {
      const presentation = useWorkspaceExplorerPresentation(root.rootId);
      return (
        <WorkspaceExplorer
          contentOnly presentation={presentation} root={root} activePaneId="pane-1"
          rootSelectionInFlight={false} queryBusy={false} openSourcePaths={new Set()} activeSource={activeSource}
          onAddRoot={async () => undefined} onLoadEntries={onLoadEntries}
          onActivateEntry={async () => undefined} onRemoveRoot={async () => true}
          onEntryDragStart={() => undefined} onEntryDragEnd={() => undefined}
        />
      );
    }
    const dom = await mountReactDom(<></>);
    layOut();
    const render = (root: WorkspaceRootBinding, activeSource: ExplorerActiveSource | null) => dom.update(
      <I18nProvider locale="en"><Explorer root={root} activeSource={activeSource} /></I18nProvider>,
    );
    const tree = () => dom.container.querySelector<HTMLElement>(".workspace-explorer-tree")!;
    const row = (name: string) => [...dom.container.querySelectorAll<HTMLElement>(".workspace-explorer-entry")]
      .find((element) => element.querySelector(".workspace-explorer-entry__name")?.textContent === name) ?? null;
    return { dom, loads, render, tree, row };
  }

  const source = (revealKey: string): ExplorerActiveSource => ({ path: `${ROOT}/archive/2025/green.parquet`, revealKey });

  test("opens the source's directories, listing each unread one, then scrolls to and selects its row", async () => {
    const { dom, loads, render, tree, row } = await mount();
    try {
      await render(nested(0), source("pane-1\u0000tab-1"));
      expect(row("archive")!.getAttribute("aria-expanded")).toBe("true");
      expect(loads).toEqual([["root-1", "id:archive"]]);

      await render(nested(1), source("pane-1\u0000tab-1"));
      expect(row("2025")!.getAttribute("aria-expanded")).toBe("true");
      expect(loads).toEqual([["root-1", "id:archive"], ["root-1", "id:archive/2025"]]);
      expect(tree().scrollTop).toBe(0);

      await render(nested(2), source("pane-1\u0000tab-1"));
      const selected = row("green.parquet")!;
      expect(selected.classList.contains("is-active-source")).toBe(true);
      expect(selected.getAttribute("aria-current")).toBe("true");
      // The row's own roving stop, without taking DOM focus from the editor.
      expect(selected.tabIndex).toBe(0);
      expect(dom.container.contains(document.activeElement)).toBe(false);
      // Fourth row (66px down) in a 66px tree: centred.
      expect(tree().scrollTop).toBe(44);
    } finally { await dom.dispose(); }
  });

  test("reveals the source again when another Pane or Tab is made active, and not otherwise", async () => {
    const { dom, render, tree, row } = await mount();
    try {
      await render(nested(2), source("pane-1\u0000tab-1"));
      expect(tree().scrollTop).toBe(44);
      // The reader scrolls away and shuts the folder.
      await act(async () => {
        tree().scrollTop = 0;
        tree().dispatchEvent(new Event("scroll"));
      });
      await dom.click(row("archive")!);
      expect(row("green.parquet")).toBeNull();

      // A re-render of the same active editor is no reason to move.
      await render(nested(2), source("pane-1\u0000tab-1"));
      expect(row("green.parquet")).toBeNull();

      // Another Pane showing the same file is.
      await render(nested(2), source("pane-2\u0000tab-2"));
      expect(row("archive")!.getAttribute("aria-expanded")).toBe("true");
      expect(row("green.parquet")!.classList.contains("is-active-source")).toBe(true);
      expect(tree().scrollTop).toBe(44);
    } finally { await dom.dispose(); }
  });

  test("reveals the same Tab again after an editor with no source was active in between", async () => {
    const { dom, render, tree, row } = await mount();
    try {
      await render(nested(2), source("pane-1\u0000tab-1"));
      await act(async () => {
        tree().scrollTop = 0;
        tree().dispatchEvent(new Event("scroll"));
      });
      await dom.click(row("archive")!);
      // A generation Tab, say, then back to the file's own Tab.
      await render(nested(2), null);
      expect(dom.container.querySelector(".is-active-source")).toBeNull();
      await render(nested(2), source("pane-1\u0000tab-1"));
      expect(row("green.parquet")!.classList.contains("is-active-source")).toBe(true);
      expect(tree().scrollTop).toBe(44);
    } finally { await dom.dispose(); }
  });

  test("lets the reader's own action in the tree end a reveal still waiting on a listing", async () => {
    const { dom, render, tree, row } = await mount();
    try {
      await render(nested(0), source("pane-1\u0000tab-1"));
      await act(async () => {
        tree().dispatchEvent(new Event("pointerdown", { bubbles: true }));
      });
      await render(nested(2), source("pane-1\u0000tab-1"));
      // The listing still lands where the reader opened it, and the source is
      // still the selection, but the tree no longer jumps to it.
      expect(row("green.parquet")).toBeNull();
      expect(tree().scrollTop).toBe(0);
    } finally { await dom.dispose(); }
  });

  test("selects nothing and opens nothing for a source outside the Root", async () => {
    const { dom, loads, render, row } = await mount();
    try {
      await render(nested(0), { path: "/Users/test/Elsewhere/green.parquet", revealKey: "pane-1\u0000tab-1" });
      expect(row("archive")!.getAttribute("aria-expanded")).toBe("false");
      expect(loads).toEqual([]);
      expect(dom.container.querySelector(".is-active-source")).toBeNull();
    } finally { await dom.dispose(); }
  });
});
