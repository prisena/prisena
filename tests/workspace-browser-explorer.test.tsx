import { ContextMenuProvider } from "../src/components/overlays/ContextMenu";
import { describe, expect, spyOn, test } from "bun:test";
import { act, useState } from "react";
import { I18nProvider, interpolate, messages, type MessageKey } from "../src/i18n";
import { createFormatters } from "../src/format";
import { formatStorageBrowserFact, StorageBrowserRootSection } from "../src/components/explorer/StorageBrowserTree";
import type { StorageBrowserFact } from "../src/components/explorer/storageBrowserRows";
import { WorkspaceExplorer, useWorkspaceExplorerPresentation } from "../src/components/explorer/WorkspaceExplorer";
import { useStorageBrowser, type StorageBrowserPort } from "../src/workbench/useStorageBrowser";
import type { StorageBrowserOpenOptions, WorkspaceRootBinding } from "../src/types";
import type { BrowserEntry, BrowserOpenSelection } from "../src/generated/wire/types";
import {
  complete,
  directoryEntry,
  entry,
  event,
  patch,
  status,
  withNavigation,
} from "./workspace-browser-fixtures";
import { scriptedPort, settle } from "./workspace-browser-port";
import { mountReactDom } from "./reactDomFixture";

const ROOT: WorkspaceRootBinding = {
  kind: "objectStore",
  rootId: "root-1",
  displayName: "warehouse",
  displayPath: "s3://warehouse/",
  removing: false,
};

/** An SFTP Mount's Root (WP10b): the pinned SSH host-key transport names the protocol. */
const SFTP_ROOT: WorkspaceRootBinding = {
  kind: "remoteDirectory",
  rootId: "root-1",
  displayName: "Exports",
  displayPath: "sftp://browse@sftp.example.test:22/srv/exports",
  remote: {
    mountId: "mount-1", connectionId: "connection-1", connectionName: "Archive",
    connectionRevision: "revision-1", transport: "sshPinnedHostKey",
    fileOpen: { kind: "none" },
  },
  removing: false,
};

/** An FTPS Mount's Root (WP11b): the pinned-certificate transport names the protocol. */
const FTPS_ROOT: WorkspaceRootBinding = {
  kind: "remoteDirectory",
  rootId: "root-1",
  displayName: "Outbox",
  displayPath: "ftps://partner@ftp.example.test:21/pub/outbox",
  remote: {
    mountId: "mount-1", connectionId: "connection-1", connectionName: "Partner",
    connectionRevision: "revision-1", transport: "ftpsPinnedCertificate",
    fileOpen: { kind: "none" },
  },
  removing: false,
};

const LEASE = "lease-1";

interface HarnessOptions {
  readonly root?: WorkspaceRootBinding;
  readonly onShowConnections?: () => void;
}

type OnOpen = (selection: BrowserOpenSelection, options?: StorageBrowserOpenOptions) => void;
function Harness({ port, onOpen, options = {} }: { port: StorageBrowserPort; onOpen?: OnOpen; options?: HarnessOptions }) {
  const root = options.root ?? ROOT;
  const browser = useStorageBrowser(port, root.rootId);
  const [scrollTop, setScrollTop] = useState(0);
  const [activeRowKey, setActiveRowKey] = useState<string | null>(null);
  const [announcement, setAnnouncement] = useState("");
  const [expanded, setExpanded] = useState(true);
  if (!browser) return null;
  return (
    <>
      <StorageBrowserRootSection
        root={root}
        browser={browser}
        presentation={{ scrollTop, activeRowKey, setScrollTop, setActiveRowKey, setAnnouncement }}
        expanded={expanded}
        onToggle={() => setExpanded((current) => !current)}
        onRemove={() => undefined}
        onOpenSelection={onOpen}
        onShowConnections={options.onShowConnections}
      />
      <output data-announcement="">{announcement}</output>
    </>
  );
}

async function mount(onOpen?: OnOpen, options: HarnessOptions = {}) {
  const native = scriptedPort();
  const dom = await mountReactDom(<I18nProvider locale="en"><ContextMenuProvider><Harness port={native.port} onOpen={onOpen} options={options} /></ContextMenuProvider></I18nProvider>);
  await act(settle);
  const emit = async (...events: Parameters<typeof native.emit>) => {
    await act(async () => {
      native.emit(...events);
      await settle();
    });
  };
  const items = () => [...dom.container.querySelectorAll<HTMLElement>('[role="treeitem"]')];
  const row = (name: string) => items().find((item) => item.querySelector(".workspace-explorer-entry__name")?.textContent === name)!;
  const button = (name: string) => row(name).querySelector<HTMLButtonElement>("button")!;
  const press = async (key: string, init: KeyboardEventInit = {}) => {
    await act(async () => {
      document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, ...init }));
      await settle();
    });
  };
  const text = () => dom.container.textContent ?? "";
  return { native, dom, emit, items, row, button, press, text };
}

describe("the Explorer's Storage Browser projection", () => {
  test("long names use measured rendered text width without mounting the whole directory", async () => {
    const view = await mount();
    const createRange = document.createRange.bind(document);
    const measured: string[] = [];
    const rangeSpy = spyOn(document, "createRange").mockImplementation(() => {
      const range = createRange();
      range.getBoundingClientRect = () => {
        const text = range.toString();
        measured.push(text);
        const right = text.startsWith("長い名前") ? 820 : 120;
        return { x: 0, y: 0, left: 0, top: 0, right, bottom: 18, width: right, height: 18, toJSON() {} };
      };
      return range;
    });
    try {
      const long = `長い名前-${"中文".repeat(80)}.parquet`;
      await view.emit(event(LEASE, 1, 1, complete(Array.from({ length: 40 }, (_, index) =>
        entry(`file-${index}`, index === 0 ? long : `file-${index}.parquet`)))));
      const spacer = view.dom.container.querySelector<HTMLElement>(".workspace-explorer-tree__spacer")!;
      expect(view.row(long)).toBeDefined();
      expect(spacer.style.minWidth).toBe("896px");
      expect(rangeSpy).toHaveBeenCalled();
      expect(measured).toContain(long);
      expect(new Set(measured).size).toBeLessThan(20);
      expect(view.dom.container.querySelectorAll(".workspace-explorer-entry__name").length).toBeLessThan(20);
    } finally { rangeSpy.mockRestore(); await view.dom.dispose(); }
  });

  test("shows only ordinary facts: what is shown and whether there is more, never protocol state", async () => {
    const view = await mount();
    try {
      await view.emit(event(LEASE, 1, 1, complete(
        [directoryEntry("d1", "docs", 11), entry("f1", "a.parquet", { size: 2_048 }), entry("f2", "b.parquet")],
        withNavigation(status(), { next: "cursor-secret", anchor: "anchor-secret" }),
      )));
      expect(view.items().map((item) => item.querySelector(".workspace-explorer-entry__name")?.textContent ?? item.textContent))
        .toEqual(["Show earlier items", "docs", "a.parquet", "b.parquet", "Show more (3 shown)"]);
      const summary = view.dom.container.querySelector(".storage-browser-summary")!.textContent;
      expect(summary).toBe("3 shown · more available · as the source reported");
      for (const secret of ["lease-1", "cursor-secret", "anchor-secret", "epoch", "sequence", "reset"]) {
        expect(view.text()).not.toContain(secret);
      }
      const docs = view.row("docs");
      expect(docs.getAttribute("aria-level")).toBe("2");
      expect(docs.getAttribute("aria-posinset")).toBe("1");
      expect(docs.getAttribute("aria-setsize")).toBe("3");
      expect(docs.getAttribute("aria-expanded")).toBe("false");
      expect(view.button("a.parquet").getAttribute("aria-description")).toBe("File · 2.00 KiB");
      const tree = view.dom.container.querySelector('[role="tree"]')!;
      expect(tree.getAttribute("aria-multiselectable")).toBe("true");
    } finally { await view.dom.dispose(); }
  });

  test("states a pause, a coverage limit and server-reported omissions in words", async () => {
    const view = await mount();
    try {
      await view.emit(event(LEASE, 1, 1, complete([entry("f1", "a.parquet")], status({
        root: { kind: "rebinding", phase: "awaitingActivation" },
        freshness: {
          state: { kind: "paused", issue: { code: "credentialUnavailable", recovery: "awaitCredentialAvailability", message: "vault" } },
          leaseAcquisition: "freshPerOperation",
          calibrationMode: "budgetedWhileActivated",
        },
        coverage: {
          scope: { kind: "queriedDirectory" },
          traversal: { kind: "partial", reason: "deadline", restartRequired: false },
          progress: { kind: "coverageLimited", reason: "directoryCapacity", policyEpoch: 1, capabilityEpoch: 1 },
          observedEntries: 1,
          unrepresentableEntries: 0,
          clientSkippedEntries: 0,
          serverSkippedEntries: 2,
        },
      }))));
      const text = view.text();
      expect(text).toContain("Configuration changed. Reconnects when you next browse here.");
      expect(text).toContain("Reconnect");
      expect(text).toContain("Paused: credentials are unavailable (the vault is locked or the credential is missing).");
      expect(text).toContain("This folder is too large to list completely (folder size limit).");
      expect(text).toContain("Showing 1 items; listing stopped early (time limit).");
      expect(text).toContain("Items the server skipped: 2");
      // The pause's recovery plan is its description, not a second line.
      const pausedNote = [...view.dom.container.querySelectorAll("p")].find((item) => item.textContent?.startsWith("Paused"))!;
      expect(pausedNote.getAttribute("title")).toContain("Unlock the credential vault in Connections");
      // Reconnect is the browsing gesture that activates the edited Root.
      const reconnect = [...view.dom.container.querySelectorAll("button")].find((item) => item.textContent === "Reconnect")!;
      await act(async () => { reconnect.click(); await settle(); });
      const update = view.native.of("observe").at(-1)!.request;
      expect(update).toMatchObject({ activation: "activateForBrowsing", directory: { kind: "root" } });
      expect(update.existing).toBeUndefined();
      expect(view.native.of("release").some((call) => call.request.view.lease === LEASE)).toBe(true);
    } finally { await view.dom.dispose(); }
  });

  test("keyboard: arrows move focus and selection, Shift extends a range, Right opens a folder", async () => {
    const view = await mount();
    try {
      await view.emit(event(LEASE, 1, 1, complete([
        directoryEntry("d1", "docs", 11, { projectionAnchor: "k1" }),
        entry("f1", "a.parquet", { projectionAnchor: "k2" }),
        entry("f2", "b.parquet", { projectionAnchor: "k3" }),
        entry("f3", "c.parquet", { projectionAnchor: "k4" }),
      ])));
      // The first row is the tree's one tab stop.
      expect(view.button("docs").tabIndex).toBe(0);
      expect(view.button("a.parquet").tabIndex).toBe(-1);
      await act(async () => { view.button("docs").focus(); });
      await view.press("ArrowDown");
      expect(document.activeElement).toBe(view.button("a.parquet"));
      expect(view.row("a.parquet").getAttribute("aria-selected")).toBe("true");
      await view.press("ArrowDown", { shiftKey: true });
      await view.press("ArrowDown", { shiftKey: true });
      expect(["a.parquet", "b.parquet", "c.parquet"].map((name) => view.row(name).getAttribute("aria-selected")))
        .toEqual(["true", "true", "true"]);
      expect(view.row("docs").getAttribute("aria-selected")).toBe("false");
      const pins = view.native.of("observe").at(-1)!.request.pins;
      expect(pins.range).toEqual({ kind: "orderedKeys", viewEpoch: 1, anchor: "k2", focus: "k4" });
      expect(pins.focus).toBe("f3");
      // Control+Space takes one row out of the range.
      await view.press(" ", { ctrlKey: true });
      expect(view.row("c.parquet").getAttribute("aria-selected")).toBe("false");
      expect(view.row("b.parquet").getAttribute("aria-selected")).toBe("true");
      await view.press("Home");
      expect(document.activeElement).toBe(view.button("docs"));
      await view.press("ArrowRight");
      const child = view.native.of("observe").find((call) => call.request.directory.kind === "entry")!.request;
      expect(child).toMatchObject({ directory: { displayId: "d1", directoryBindingEpoch: 11 }, activation: "activateForBrowsing" });
      expect(view.row("docs").getAttribute("aria-expanded")).toBe("true");
      expect(view.text()).toContain("Loading…");
      await view.press("ArrowLeft");
      expect(view.row("docs").getAttribute("aria-expanded")).toBe("false");
    } finally { await view.dom.dispose(); }
  });

  test("keyboard navigation keeps its target visible when selection republishes the rows in a short viewport", async () => {
    const view = await mount();
    try {
      await view.emit(event(LEASE, 1, 1, complete(Array.from({ length: 10 }, (_, index) => (
        entry(`f${index}`, `file-${index}.parquet`)
      )))));
      const viewport = view.dom.container.querySelector<HTMLElement>(".storage-browser-tree")!;
      // Supply only the measured viewport height: HappyDOM does not lay out
      // pixels. The test exercises the real controller/React scroll updates.
      Object.defineProperty(viewport, "clientHeight", { configurable: true, value: 54 });
      await act(async () => { view.button("file-0.parquet").focus(); await settle(); });
      for (let index = 0; index < 6; index += 1) await view.press("ArrowDown");
      expect(document.activeElement === view.button("file-6.parquet")).toBe(true);
      expect(view.row("file-6.parquet").getAttribute("aria-selected")).toBe("true");
      expect(viewport.scrollTop).toBe(100);
      await view.press("End");
      expect(document.activeElement === view.button("file-9.parquet")).toBe(true);
      expect(viewport.scrollTop).toBe(166);
      await view.press("Home");
      expect(document.activeElement === view.button("file-0.parquet")).toBe(true);
      expect(viewport.scrollTop).toBe(0);
      for (let index = 0; index < 6; index += 1) await view.press("ArrowDown");
      await view.emit(event(LEASE, 1, 2, patch(1, {
        upserts: [entry("before", "before.parquet")],
        order: ["before", ...Array.from({ length: 10 }, (_, index) => `f${index}`)],
      })));
      // A later native change above the viewport still keeps its retained top
      // row at the same offset: keyboard scrolling did not disable anchoring.
      expect(viewport.scrollTop).toBe(122);
      expect(document.activeElement === view.button("file-6.parquet")).toBe(true);
    } finally { await view.dom.dispose(); }
  });

  test("keyboard scrolling uses mixed copy-row heights and reaches an initially virtualized last row", async () => {
    const copyRoot: WorkspaceRootBinding = {
      ...SFTP_ROOT, remote: { ...SFTP_ROOT.remote!, fileOpen: { kind: "copy", limitBytes: 512 * 1024 * 1024 } },
    };
    let opens = 0;
    const view = await mount(() => { opens += 1; }, { root: copyRoot });
    try {
      await view.emit(event(LEASE, 1, 1, complete(Array.from({ length: 30 }, (_, index) => (
        index % 2 === 0
          ? directoryEntry(`r${index}`, `row-${index}`, index + 1)
          : entry(`r${index}`, `row-${index}`, { size: 100, recognition: {
            kind: "candidates", candidates: [{ formatId: "parquet", callability: "unknown" }],
          } })
      )))));
      const viewport = view.dom.container.querySelector<HTMLElement>(".storage-browser-tree")!;
      Object.defineProperty(viewport, "clientHeight", { configurable: true, value: 54 });
      expect(view.row("row-29")).toBeUndefined();
      await act(async () => { view.button("row-0").focus(); await settle(); });
      for (let index = 0; index < 6; index += 1) await view.press("ArrowDown");
      expect(document.activeElement === view.button("row-6")).toBe(true);
      expect(viewport.scrollTop).toBe(166);
      await view.press("End");
      expect(document.activeElement === view.button("row-29")).toBe(true);
      expect(viewport.scrollTop).toBe(936);
      await view.press("Home");
      expect(document.activeElement === view.button("row-0")).toBe(true);
      expect(viewport.scrollTop).toBe(0);
      expect(opens).toBe(0);
    } finally { await view.dom.dispose(); }
  });

  test("a focused row that leaves the window hands focus on and the reason is announced", async () => {
    const view = await mount();
    try {
      await view.emit(event(LEASE, 1, 1, complete([entry("f1", "a.parquet"), entry("f2", "b.parquet"), entry("f3", "c.parquet")])));
      await act(async () => { view.button("b.parquet").focus(); });
      await view.emit(event(LEASE, 1, 2, patch(1, { removals: [{ displayId: "f2", reason: "windowEvicted" }], order: ["f1", "f3"] })));
      // As in the Workspace tree, the row now at the vacated place takes focus.
      expect(document.activeElement === view.button("c.parquet")).toBe(true);
      const announcement = view.dom.container.querySelector("[data-announcement]")!.textContent;
      expect(announcement).toBe("“b.parquet” is no longer shown: it moved out of the kept window.");
      expect(view.dom.container.querySelector(".storage-browser-summary")!.textContent).toBe(announcement);
      // Removal from the view never claims the file was deleted.
      expect(view.text()).not.toMatch(/delet/i);
    } finally { await view.dom.dispose(); }
  });

  test("Show more advances the listing; a file row hands its Open intention on, never opening it here", async () => {
    let opened = 0;
    const view = await mount(() => { opened += 1; });
    try {
      await view.emit(event(LEASE, 1, 1, complete([entry("f1", "a.parquet", { kind: "file", recognition: { kind: "candidates", candidates: [{ formatId: "parquet", callability: "unknown" }] } })],
        withNavigation(status(), { next: "cursor-1" }))));
      const more = [...view.dom.container.querySelectorAll("button")].find((item) => item.textContent?.startsWith("Show more"))!;
      await act(async () => { more.click(); await settle(); });
      expect(view.native.of("advance").map((call) => call.request.intent)).toEqual([{ kind: "next", cursor: "cursor-1" }]);
      await act(async () => { view.button("a.parquet").focus(); });
      await view.press("Enter");
      expect(opened).toBe(1);
    } finally { await view.dom.dispose(); }
  });
});

describe("an SFTP Root in the Explorer (WP10b review)", () => {
  const parquet = () => entry("f1", "a.parquet", { kind: "file", recognition: { kind: "candidates", candidates: [{ formatId: "parquet", callability: "unknown" }] } });

  test("its file rows offer no Open, and its summary says opening is not available yet (F8)", async () => {
    let opened = 0;
    const view = await mount(() => { opened += 1; }, { root: SFTP_ROOT });
    try {
      await view.emit(event(LEASE, 1, 1, complete([parquet()], status({
        freshness: { state: { kind: "observed" }, leaseAcquisition: "freshPerOperation", calibrationMode: "budgetedWhileActivated" },
      }))));
      expect(view.dom.container.querySelector(".workspace-explorer-root__kind")!.textContent).toBe("SFTP");
      expect(view.dom.container.querySelector(".storage-browser-summary")!.textContent).toContain("Opening files from this source is not available yet");
      expect(view.button("a.parquet").getAttribute("aria-keyshortcuts")).toBeNull();
      await act(async () => { view.button("a.parquet").focus(); });
      await view.press("Enter");
      await view.press("F10", { shiftKey: true });
      expect([...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].some((item) => item.textContent === "Open")).toBe(false);
      await act(async () => { view.button("a.parquet").dispatchEvent(new MouseEvent("dblclick", { bubbles: true })); await settle(); });
      expect(opened).toBe(0);
    } finally { await view.dom.dispose(); }
  });

  test("a host key to review reads as a review, and a locked vault offers to show Connections (F2, F4)", async () => {
    let shown = 0;
    const view = await mount(undefined, { root: SFTP_ROOT, onShowConnections: () => { shown += 1; } });
    try {
      await view.emit(event(LEASE, 1, 1, complete([entry("f1", "a.parquet")], status({
        root: { kind: "paused", issue: { code: "trustChanged", recovery: "awaitTrustRepair", message: "TrustChanged" } },
        freshness: {
          state: { kind: "paused", issue: { code: "credentialUnavailable", recovery: "awaitCredentialAvailability", message: "vault" } },
          leaseAcquisition: "freshPerOperation",
          calibrationMode: "budgetedWhileActivated",
        },
      }))));
      const text = view.text();
      expect(text).toContain("Paused: the server's host key needs review in Connections.");
      expect(text).not.toContain("identity changed");
      expect(text).toContain("Paused: credentials are unavailable (the vault is locked or the credential is missing).");
      expect(text).not.toContain("Refresh to try again.");
      const open = [...view.dom.container.querySelectorAll("button")].filter((item) => item.textContent === "Open Connections");
      expect(open).toHaveLength(1);
      await act(async () => { open[0].click(); await settle(); });
      expect(shown).toBe(1);
    } finally { await view.dom.dispose(); }
  });

  test("a Window without the Connections view offers no action it cannot take", async () => {
    const view = await mount(undefined, { root: SFTP_ROOT });
    try {
      await view.emit(event(LEASE, 1, 1, complete([entry("f1", "a.parquet")], status({
        root: { kind: "paused", issue: { code: "credentialUnavailable", recovery: "awaitCredentialAvailability", message: "vault" } },
      }))));
      expect(view.text()).toContain("Paused: credentials are unavailable (the vault is locked or the credential is missing).");
      expect([...view.dom.container.querySelectorAll("button")].some((item) => item.textContent === "Open Connections")).toBe(false);
    } finally { await view.dom.dispose(); }
  });
});

describe("Open Copy rows (B-R23 presentation)", () => {
  test("the exact cap remains openable and one extra byte shows only an exact-size refusal", async () => {
    const limit = 512 * 1024 * 1024;
    const copyRoot: WorkspaceRootBinding = { ...SFTP_ROOT, remote: { ...SFTP_ROOT.remote!, fileOpen: { kind: "copy", limitBytes: limit } } };
    const opened: string[] = [];
    const view = await mount((selection) => { opened.push(selection.displayId); }, { root: copyRoot });
    const recognition: BrowserEntry["recognition"] = { kind: "candidates", candidates: [{ formatId: "parquet", callability: "unknown" }] };
    try {
      await view.emit(event(LEASE, 1, 1, complete([
        entry("equal", "at-limit.parquet", { size: limit, recognition }),
        entry("above", "too-large.parquet", { size: limit + 1, recognition }),
      ], status())));
      const equal = view.row("at-limit.parquet");
      const atLimit = equal.querySelector<HTMLButtonElement>(".storage-browser-copy-entry__open")!;
      expect(atLimit.getAttribute("aria-disabled")).not.toBe("true");
      expect(equal.textContent).toContain("Copies 512 MiB to a temporary file on this Mac, then opens the copy");
      await view.dom.click(atLimit);
      const above = view.row("too-large.parquet");
      const disabled = above.querySelector<HTMLButtonElement>(".storage-browser-copy-entry__open")!;
      expect(disabled.getAttribute("aria-disabled")).toBe("true");
      expect(above.textContent).toContain("Larger than the 512 MiB copy limit (536,870,913 bytes)");
      expect(above.textContent).not.toContain("Copies ");
      expect(disabled.title).not.toContain("Copies ");
      const description = view.button("too-large.parquet").getAttribute("aria-description");
      expect(description).toContain("536,870,913 bytes");
      expect(description).not.toContain("File · 512 MiB");
      expect(description).not.toContain("Copies ");
      await view.dom.click(disabled);
      expect(opened).toEqual(["equal"]);
    } finally { await view.dom.dispose(); }
  });

  for (const base of [SFTP_ROOT, FTPS_ROOT]) {
    test(`${base.remote!.transport}: action, keyboard, double click and context menus echo the displayed cap`, async () => {
      const limit = 4_096;
      const copyRoot: WorkspaceRootBinding = { ...base, remote: { ...base.remote!, fileOpen: { kind: "copy", limitBytes: limit } } };
      const calls: { selection: BrowserOpenSelection; options?: StorageBrowserOpenOptions }[] = [];
      const view = await mount((selection, options) => { calls.push({ selection, options }); }, { root: copyRoot });
      const recognition: BrowserEntry["recognition"] = { kind: "candidates", candidates: [{ formatId: "parquet", callability: "unknown" }] };
      try {
        await view.emit(event(LEASE, 1, 1, complete([
          entry("small", "small.parquet", { size: 2_048, recognition }),
          entry("large", "large.parquet", { size: limit + 1, recognition }),
          directoryEntry("dir", "table.parquet", 42, { recognition }),
          entry("text", "notes.txt"),
        ], status({ freshness: { state: { kind: "observed" }, leaseAcquisition: "freshPerOperation", calibrationMode: "budgetedWhileActivated" } }))));
        const summary = view.dom.container.querySelector(".storage-browser-summary")!.textContent;
        expect(summary).toContain("files open as a temporary copy on this Mac (up to 4.00 KiB)");
        expect(summary).toContain("same-name replacements are not detected");
        expect(summary).toContain("signs in again");
        const small = view.row("small.parquet");
        expect(small.textContent).toContain("Copies 2.00 KiB to a temporary file on this Mac, then opens the copy");
        const action = small.querySelector<HTMLButtonElement>(".storage-browser-copy-entry__open")!;
        expect(action.textContent).toBe("Open Copy");
        expect(view.button("small.parquet").getAttribute("draggable")).toBe("true");
        await view.dom.click(action);
        await act(async () => { view.button("small.parquet").focus(); });
        await view.press("Enter");
        await act(async () => { view.button("small.parquet").dispatchEvent(new MouseEvent("dblclick", { bubbles: true })); await settle(); });
        await view.press("F10", { shiftKey: true });
        let menuItem = [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find((item) => item.textContent === "Open Copy")!;
        expect(menuItem).toBeDefined();
        await view.dom.click(menuItem);
        await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)); await settle(); });
        await act(async () => { view.button("small.parquet").dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, clientX: 10, clientY: 20 })); await settle(); });
        menuItem = [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find((item) => item.textContent === "Open Copy")!;
        await view.dom.click(menuItem);
        await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)); await settle(); });
        expect(calls).toHaveLength(5);
        for (const call of calls) {
          expect(call.selection).toEqual({ kind: "currentNameBinding", view: { lease: LEASE, epoch: 1 }, displayId: "small" });
          expect(call.options?.copy).toEqual({ limitBytes: limit });
          expect(call.options?.copyServer).toBe(base === SFTP_ROOT ? "sftp.example.test:22" : "ftp.example.test:21");
          expect(call.options?.sourceName).toBe("small.parquet");
        }
        const large = view.row("large.parquet");
        expect(large.textContent).toContain("Larger than the 4.00 KiB copy limit");
        expect(large.querySelector(".storage-browser-copy-entry__open")!.getAttribute("aria-disabled")).toBe("true");
        expect(view.button("large.parquet").getAttribute("aria-description")).toContain("copy limit");
        expect(view.button("large.parquet").getAttribute("draggable")).toBe("false");
        await view.dom.click(large.querySelector<HTMLButtonElement>(".storage-browser-copy-entry__open")!);
        await act(async () => { view.button("large.parquet").focus(); });
        await view.press("Enter");
        await view.press("F10", { shiftKey: true });
        const disabledMenu = [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find((item) => item.textContent === "Open Copy")!;
        expect(disabledMenu.outerHTML).toContain('data-disabled=""');
        expect(disabledMenu.getAttribute("title")).toContain("copy limit");
        expect(calls).toHaveLength(5);
        expect(view.row("table.parquet").querySelector(".storage-browser-copy-entry__open")).toBeNull();
        expect(view.row("notes.txt").querySelector(".storage-browser-copy-entry__open")).toBeNull();
      } finally { await view.dom.dispose(); }
    });
  }

  test("a retained row under an inactive Root offers no copy action", async () => {
    const copyRoot: WorkspaceRootBinding = { ...SFTP_ROOT, remote: { ...SFTP_ROOT.remote!, fileOpen: { kind: "copy", limitBytes: 4096 } } };
    const view = await mount(() => { throw new Error("Inactive Root opened a copy"); }, { root: copyRoot });
    try {
      await view.emit(event(LEASE, 1, 1, complete([entry("file", "example.parquet", { size: 1024,
        recognition: { kind: "candidates", candidates: [{ formatId: "parquet", callability: "unknown" }] },
      })], status({ root: { kind: "notActivated" } }))));
      expect(view.dom.container.querySelector(".storage-browser-copy-entry__open")).toBeNull();
      await act(async () => { view.button("example.parquet").focus(); });
      await view.press("Enter");
    } finally { await view.dom.dispose(); }
  });
});

describe("an FTPS Root in the Explorer (WP11b)", () => {
  const parquet = () => entry("f1", "a.parquet", { kind: "file", recognition: { kind: "candidates", candidates: [{ formatId: "parquet", callability: "unknown" }] } });

  test("its file rows offer no Open, and its summary states FTPS's own limits", async () => {
    let opened = 0;
    const view = await mount(() => { opened += 1; }, { root: FTPS_ROOT });
    try {
      await view.emit(event(LEASE, 1, 1, complete([parquet()], status({
        freshness: { state: { kind: "observed" }, leaseAcquisition: "freshPerOperation", calibrationMode: "budgetedWhileActivated" },
      }))));
      expect(view.dom.container.querySelector(".workspace-explorer-root__kind")!.textContent).toBe("FTPS");
      const summary = view.dom.container.querySelector(".storage-browser-summary")!.textContent;
      expect(summary).toContain("mirrors what the server last reported");
      expect(summary).toContain("each refresh opens a new TLS connection and signs in again");
      expect(summary).toContain("same-name replacements are not detected");
      expect(summary).toContain("Opening files from this source is not available yet");
      expect(view.button("a.parquet").getAttribute("aria-keyshortcuts")).toBeNull();
      await act(async () => { view.button("a.parquet").focus(); });
      await view.press("Enter");
      await view.press("F10", { shiftKey: true });
      expect([...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].some((item) => item.textContent === "Open")).toBe(false);
      await act(async () => { view.button("a.parquet").dispatchEvent(new MouseEvent("dblclick", { bubbles: true })); await settle(); });
      expect(opened).toBe(0);
    } finally { await view.dom.dispose(); }
  });

  test("a certificate to review reads neutrally, and a locked vault offers to show Connections", async () => {
    let shown = 0;
    const view = await mount(undefined, { root: FTPS_ROOT, onShowConnections: () => { shown += 1; } });
    try {
      await view.emit(event(LEASE, 1, 1, complete([entry("f1", "a.parquet")], status({
        root: { kind: "paused", issue: { code: "trustChanged", recovery: "awaitTrustRepair", message: "TrustChanged" } },
        freshness: {
          state: { kind: "paused", issue: { code: "credentialUnavailable", recovery: "awaitCredentialAvailability", message: "vault" } },
          leaseAcquisition: "freshPerOperation",
          calibrationMode: "budgetedWhileActivated",
        },
      }))));
      const text = view.text();
      expect(text).toContain("Paused: the server's certificate could not be verified; review it in Connections.");
      expect(text).not.toContain("identity changed");
      expect(text).not.toMatch(/certificate changed/i);
      expect(text).toContain("Paused: credentials are unavailable (the vault is locked or the credential is missing).");
      const open = [...view.dom.container.querySelectorAll("button")].filter((item) => item.textContent === "Open Connections");
      expect(open).toHaveLength(1);
      await act(async () => { open[0].click(); await settle(); });
      expect(shown).toBe(1);
    } finally { await view.dom.dispose(); }
  });

  test("a server without MLSD or that refused TLS says why in FTPS's words", async () => {
    const view = await mount(undefined, { root: FTPS_ROOT });
    try {
      await view.emit(event(LEASE, 1, 1, complete([], status({
        root: { kind: "paused", issue: {
          code: "unsupportedPath", recovery: "terminal", message: "UnsupportedPath", qualificationReason: "tlsListingNotQualified",
        } },
      }))));
      expect(view.text()).toContain("Paused: the server refused TLS (AUTH TLS) or data-channel protection (PBSZ/PROT P), or a data connection presented another certificate than the trusted one; Check Path in Connections tells which.");
    } finally { await view.dom.dispose(); }
  });
});

test("candidate directories open from the legacy keyboard menu and arrows still disclose", async () => {
  let opened = 0; const view = await mount(() => { opened += 1; });
  try {
    await view.emit(event(LEASE, 1, 1, complete([{ ...directoryEntry("table", "table", 11),
      recognition: { kind: "candidates", candidates: [{ formatId: "delta", callability: "supported" }] } }])));
    await act(async () => { view.button("table").focus(); });
    await view.press("F10", { shiftKey: true });
    const open = [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find(e => e.textContent === "Open");
    expect(open).toBeDefined();
    await act(async () => { open!.focus(); });
    await view.press("Enter");
    expect(opened).toBe(1);
    await act(async () => { view.button("table").focus(); });
    await view.press("ArrowRight");
    expect(view.row("table").getAttribute("aria-expanded")).toBe("true");
    await view.press("ArrowLeft");
    expect(view.row("table").getAttribute("aria-expanded")).toBe("false");
  } finally { await view.dom.dispose(); }
});

describe("times on the projection", () => {
  test("a timestamp no Date can hold renders as unknown instead of throwing (P1-3)", async () => {
    const view = await mount();
    try {
      const far = Number.MAX_SAFE_INTEGER;
      await view.emit(event(LEASE, 1, 1, complete(
        [entry("f1", "a.parquet", { size: 1, modified: { unixSeconds: far, nanoseconds: 999_999_999, precision: "seconds" } })],
        status({
          freshness: {
            ...status().freshness,
            lastCalibration: { scope: { kind: "queriedDirectory" }, startedAtUnixMs: -far, finishedAtUnixMs: far },
          },
        }),
      )));
      expect(view.dom.container.querySelector(".storage-browser-summary")!.textContent)
        .toBe("1 shown · as the source reported · folder checked (time unknown)");
      // The modification time is left out rather than invented or thrown.
      expect(view.button("a.parquet").getAttribute("aria-description")).toBe("File · 1 B");
    } finally { await view.dom.dispose(); }
  });

  test("a check on another day carries its date; one today reads as a time (P2-7)", () => {
    const formats = createFormatters("en");
    const t = (key: MessageKey, params?: Record<string, string | number>) => interpolate(messages[key], params);
    const now = new Date(2026, 9, 30, 12, 0, 0).getTime();
    const checked = (unixMs: number): StorageBrowserFact => ({
      tone: "info",
      message: "storageBrowser.summary.checkedFolder",
      params: { time: { kind: "time", unixMs } },
    });
    const earlier = formatStorageBrowserFact(checked(new Date(2020, 0, 2, 9, 30, 0).getTime()), t, formats, now);
    expect(earlier).toContain("2020");
    const today = formatStorageBrowserFact(checked(new Date(2026, 9, 30, 11, 59, 0).getTime()), t, formats, now);
    expect(today).not.toContain("2026");
    expect(today.startsWith("folder checked ")).toBe(true);
  });
});

describe("the Explorer switch", () => {
  test("renders the projection only when the presentation carries a Storage Browser", async () => {
    const native = scriptedPort();
    function Explorer() {
      const presentation = useWorkspaceExplorerPresentation(ROOT.rootId);
      const browser = useStorageBrowser(native.port, ROOT.rootId);
      return (
        <WorkspaceExplorer
          contentOnly presentation={{ ...presentation, storageBrowser: browser }} root={ROOT}
          rootSelectionInFlight={false}
          onAddRoot={async () => undefined}
          onRemoveRoot={async () => true}
          onEntryDragStart={() => undefined} onEntryDragEnd={() => undefined}
        />
      );
    }
    const dom = await mountReactDom(<I18nProvider locale="en"><Explorer /></I18nProvider>);
    try {
      await act(settle);
      await act(async () => {
        native.emit(event(LEASE, 1, 1, complete([entry("f1", "a.parquet")])));
        await settle();
      });
      expect(dom.container.querySelector(".storage-browser-root")).not.toBeNull();
      expect(dom.container.querySelector('[aria-label="Storage entries"]')).not.toBeNull();
      // The current Workspace Root path is not asked to list anything.
      expect(dom.container.querySelector('[aria-label="Workspace entries"]')).toBeNull();
      // The heading's refresh is the projection's diagnostic re-observation.
      const refresh = dom.container.querySelector<HTMLButtonElement>('[aria-label="Refresh discovery in warehouse"]')!;
      await act(async () => { refresh.click(); await settle(); });
      expect(native.of("observe").at(-1)!.request).toMatchObject({ freshness: "explicitRetry", activation: "activateForBrowsing" });
    } finally { await dom.dispose(); }
  });

  test("without a Storage Browser the Explorer never renders a legacy tree", async () => {
    const dom = await mountReactDom(<></>);
    function Explorer() {
      const presentation = useWorkspaceExplorerPresentation(ROOT.rootId);
      return (
        <WorkspaceExplorer
          contentOnly presentation={{ ...presentation, storageBrowser: null }}
          root={ROOT}
          rootSelectionInFlight={false}
          onAddRoot={async () => undefined}
          onRemoveRoot={async () => true}
          onEntryDragStart={() => undefined} onEntryDragEnd={() => undefined}
        />
      );
    }
    try {
      await dom.update(<I18nProvider locale="en"><Explorer /></I18nProvider>);
      expect(dom.container.querySelector(".storage-browser-root")).toBeNull();
      expect(dom.container.querySelector('[aria-label="Workspace entries"]')).toBeNull();
    } finally { await dom.dispose(); }
  });
});
