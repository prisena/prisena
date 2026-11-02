import { expect, test } from "bun:test";
import { act, useState } from "react";
import { ContextMenuProvider } from "../src/components/overlays/ContextMenu";
import { StorageBrowserRootSection, formatStorageBrowserFact } from "../src/components/explorer/StorageBrowserTree";
import { committedLayoutHint, flattenStorageBrowser, layoutHintFacts, storageBrowserShowsLayoutHints } from "../src/components/explorer/storageBrowserRows";
import { formatIcon } from "../src/components/primitives/targetKindIcon";
import { formatLabelKey } from "../src/formats/frontend/targetPresentation";
import { I18nProvider, interpolate, messages, type MessageKey } from "../src/i18n";
import { createFormatters } from "../src/format";
import type { BrowserLayoutHint, BrowserOpenSelection, BrowserViewStatus } from "../src/generated/wire/types";
import type { WorkspaceRootBinding } from "../src/types";
import { createBrowserProjection, applyBrowserEvent, projectionRows } from "../src/workbench/workspaceBrowserReducer";
import { createStorageBrowserController, useStorageBrowser, STORAGE_BROWSER_ROOT, childDirectoryKey, type StorageBrowserPort, type StorageBrowserSnapshot } from "../src/workbench/useStorageBrowser";
import { createStorageBrowserMockPort } from "../src/workbench/storageBrowserMock";
import { cloneBrowserConnectionRegistry, replaceBrowserConnectionRegistry } from "../src/api/browserFixtures";
import { decodeBrowserEvent } from "../src/workbench/storageBrowserWire";
import { complete, directoryEntry, entry, event, status, statusEvent, segmented, encodedBytes, withNavigation } from "./workspace-browser-fixtures";
import { scriptedPort, settle } from "./workspace-browser-port";
import { mountReactDom } from "./reactDomFixture";

const ROOT: WorkspaceRootBinding = {
  kind: "objectStore", rootId: "root-1", displayName: "warehouse", displayPath: "s3://warehouse/",
  remote: { mountId: "mount-1", connectionId: "connection-1", connectionName: "Warehouse",
    connectionRevision: "revision-1", transport: "httpsSystemTrust", fileOpen: { kind: "direct" } },
  removing: false, entries: { status: "idle", items: [], truncated: false, error: null },
};
const SINGLE: BrowserLayoutHint = { formats: [{ formatId: "delta", callability: "unsupported" }] };
const AMBIGUOUS: BrowserLayoutHint = { formats: [
  { formatId: "delta", callability: "unsupported" }, { formatId: "iceberg", callability: "notQualified" },
] };
const display = (formatId: string) => { const key = formatLabelKey(formatId); return key ? messages[key] : formatId; };
const t = (key: MessageKey, params?: Record<string, string | number>) => interpolate(messages[key], params);
const description = (hint: BrowserLayoutHint) => layoutHintFacts(hint).map((fact) => formatStorageBrowserFact(fact, t, createFormatters("en"))).join(" · ");

function Harness({ port, root, onOpen }: { port: StorageBrowserPort; root: WorkspaceRootBinding; onOpen(selection: BrowserOpenSelection): void }) {
  const browser = useStorageBrowser(port, root.rootId);
  const [expanded, setExpanded] = useState(true);
  const [scrollTop, setScrollTop] = useState(0);
  const [activeRowKey, setActiveRowKey] = useState<string | null>(null);
  const [, setAnnouncement] = useState("");
  if (!browser) return null;
  return <StorageBrowserRootSection root={root} browser={browser} expanded={expanded}
    onToggle={() => setExpanded((value) => !value)} onRemove={() => {}} onOpenSelection={onOpen}
    presentation={{ scrollTop, setScrollTop, activeRowKey, setActiveRowKey, setAnnouncement }} />;
}

async function mount(root = ROOT) {
  const native = scriptedPort();
  const opened: BrowserOpenSelection[] = [];
  const dom = await mountReactDom(<I18nProvider locale="en"><ContextMenuProvider>
    <Harness port={native.port} root={root} onOpen={(selection) => opened.push(selection)} />
  </ContextMenuProvider></I18nProvider>);
  await act(settle);
  const emit = async (...values: Parameters<typeof native.emit>) => {
    await act(async () => { native.emit(...values); await settle(); });
  };
  const row = (name: string) => [...dom.container.querySelectorAll<HTMLElement>('[role="treeitem"]')]
    .find((item) => item.querySelector(".workspace-explorer-entry__name")?.textContent === name)!;
  const button = (name: string) => row(name).querySelector<HTMLButtonElement>("button")!;
  const rootToggle = () => dom.container.querySelector<HTMLButtonElement>(".workspace-explorer-root__toggle")!;
  const click = async (target: HTMLElement) => { await act(async () => { target.click(); await settle(); }); };
  const key = async (target: HTMLElement, value: string, extra: KeyboardEventInit = {}) => {
    await act(async () => { target.focus(); await settle(); });
    await act(async () => { target.dispatchEvent(new KeyboardEvent("keydown", { key: value, bubbles: true, ...extra })); await settle(); });
  };
  return { native, dom, opened, emit, row, button, rootToggle, click, key };
}

test("a remote Root shows every native hint and callability without adding an Open control", async () => {
  const view = await mount();
  try {
    await view.emit(event("lease-1", 1, 1, complete([], status({ layoutHint: AMBIGUOUS }))));
    const root = view.rootToggle();
    expect(root.getAttribute("aria-description")).toBe(description(AMBIGUOUS));
    const summary = view.dom.container.querySelector(".storage-browser-summary")!.textContent!;
    expect(summary).toContain(display("delta"));
    expect(summary).toContain(display("iceberg"));
    expect(summary).toContain("remote table reading is unavailable");
    expect(summary).toContain("remote table reading is not qualified");
    expect(root.querySelector('[data-layout-hint-mark="ambiguous"] .workbench-icon--dataFile')).not.toBeNull();
    expect(view.dom.container.querySelector('[data-layout-hint-mark] button')).toBeNull();
    expect(view.dom.container.querySelector('[data-layout-hint-mark] .spinner')).toBeNull();
    // Root's existing button remains a toggle, not a source action.
    expect(view.opened).toEqual([]);
    await view.click(root);
    expect(view.dom.container.querySelector("[data-layout-hint-mark]")).toBeNull();
    expect(view.dom.container.textContent).not.toContain("Layout hints");
  } finally { await view.dom.dispose(); }
});

test("only an expanded directory's own committed lease decorates its row; collapse and late replies cannot retain it", async () => {
  const view = await mount();
  try {
    await view.emit(event("lease-1", 1, 1, complete([
      directoryEntry("table", "orders", 11), directoryEntry("other", "other", 12),
    ], status({ layoutHint: AMBIGUOUS }))));
    expect(view.row("orders").querySelector("[data-layout-hint-mark]")).toBeNull();
    await view.click(view.button("orders"));
    await view.emit(event("lease-2", 1, 1, complete([directoryEntry("marker", "_delta_log", 21)], status({ layoutHint: SINGLE }))));
    expect(view.row("orders").querySelector(`[data-layout-hint-mark="single"] .workbench-icon--${formatIcon("delta")}`)).not.toBeNull();
    expect(view.row("other").querySelector("[data-layout-hint-mark]")).toBeNull();
    expect(view.button("orders").getAttribute("aria-description")).toContain(description(SINGLE));
    expect(view.row("orders").style.height).toBe("22px");
    const observations = view.native.calls.filter((call) => call.kind === "observe").length;
    await view.emit(event("lease-2", 1, 2, statusEvent({ epoch: 1, sequence: 1 }, status({ layoutHint: AMBIGUOUS }))));
    expect(view.native.calls.filter((call) => call.kind === "observe")).toHaveLength(observations);
    expect(view.row("orders").textContent).toContain(display("iceberg"));
    await view.click(view.button("orders"));
    expect(view.row("orders").querySelector("[data-layout-hint-mark]")).toBeNull();
    await view.emit(event("lease-2", 1, 3, statusEvent({ epoch: 1, sequence: 1 }, status({ layoutHint: SINGLE }))));
    expect(view.row("orders").querySelector("[data-layout-hint-mark]")).toBeNull();
    await view.click(view.button("orders"));
    expect(view.row("orders").querySelector("[data-layout-hint-mark]")).toBeNull();
  } finally { await view.dom.dispose(); }
});

test("directory hints do not add double-click, Enter, context-menu or drag Open, while existing file Open remains", async () => {
  const view = await mount();
  try {
    await view.emit(event("lease-1", 1, 1, complete([
      directoryEntry("table", "orders", 11), entry("file", "sample.parquet", { recognition: {
        kind: "candidates", candidates: [{ formatId: "parquet", callability: "supported" }],
      } }),
    ])));
    await view.click(view.button("orders"));
    await view.emit(event("lease-2", 1, 1, complete([], status({ layoutHint: SINGLE }))));
    await act(async () => { view.button("orders").dispatchEvent(new MouseEvent("dblclick", { bubbles: true })); await settle(); });
    await view.key(view.button("orders"), "F10", { shiftKey: true });
    expect(document.querySelector('[role="menuitem"]')).toBeNull();
    expect(view.button("orders").getAttribute("draggable")).toBe("false");
    await view.key(view.button("orders"), "Enter");
    expect(view.row("orders").getAttribute("aria-expanded")).toBe("false");
    expect(view.opened).toEqual([]);
    await act(async () => { view.button("sample.parquet").dispatchEvent(new MouseEvent("dblclick", { bubbles: true })); await settle(); });
    expect(view.opened).toHaveLength(1);
  } finally { await view.dom.dispose(); }
});

test("layout presentation follows snapshot commit and status removal without inferring a negative", async () => {
  const view = await mount();
  try {
    await view.emit(event("lease-1", 1, 1, complete([], status({ layoutHint: SINGLE }))));
    const replacement = segmented("lease-1", 1, 2, "layout-replacement", [[entry("new")]], status({ layoutHint: AMBIGUOUS }));
    await view.emit(...replacement.slice(0, -1));
    expect(view.rootToggle().getAttribute("aria-description")).toBe(description(SINGLE));
    await view.emit(replacement[replacement.length - 1]);
    expect(view.rootToggle().getAttribute("aria-description")).toBe(description(AMBIGUOUS));
    await view.emit(event("lease-1", 1, 5, statusEvent({ epoch: 1, sequence: 4 }, status())));
    expect(view.dom.container.querySelector("[data-layout-hint-mark]")).toBeNull();
    expect(view.dom.container.textContent).not.toContain("not a table");
  } finally { await view.dom.dispose(); }
});

test("Local and unclassified roots remain unchanged, and supported callability does not become an Open hint", async () => {
  const local: WorkspaceRootBinding = { ...ROOT, kind: "localDirectory", displayPath: "/fixtures", remote: undefined };
  const view = await mount(local);
  try {
    await view.emit(event("lease-1", 1, 1, complete([], status({ layoutHint: SINGLE }))));
    expect(view.dom.container.querySelector("[data-layout-hint-mark]")).toBeNull();
    expect(storageBrowserShowsLayoutHints(local)).toBe(false);
    expect(storageBrowserShowsLayoutHints({ ...local, remote: ROOT.remote })).toBe(false);
    expect(storageBrowserShowsLayoutHints({ ...ROOT, remote: undefined })).toBe(false);
    for (const transport of ["hdfsGssapiPrivacy", "futureTransport"]) {
      // A later generated transport must remain excluded until explicitly adopted.
      const other = { ...ROOT, kind: "remoteDirectory", remote: { ...ROOT.remote, transport } } as unknown as WorkspaceRootBinding;
      expect(storageBrowserShowsLayoutHints(other)).toBe(false);
    }
    const supported: BrowserLayoutHint = { formats: [{ formatId: "future-format", callability: "supported" }] };
    expect(description(supported)).toBe("Layout hint · future-format: source support reported; this layout hint cannot be opened");
    expect(description(supported)).not.toContain("unavailable");
  } finally { await view.dom.dispose(); }
});

test("all native callability states stay distinct, and an ambiguous bounded list retains every format", async () => {
  const expected = {
    unsupported: "remote table reading is unavailable",
    notQualified: "remote table reading is not qualified",
    supported: "source support reported; this layout hint cannot be opened",
    unknown: "remote table reading support is unknown",
    disallowed: "remote table reading is not allowed",
  } as const;
  for (const callability of Object.keys(expected) as (keyof typeof expected)[]) {
    expect(description({ formats: [{ formatId: "future-format", callability }] })).toContain(expected[callability]);
  }
  const full: BrowserLayoutHint = { formats: [
    { formatId: "format-00", callability: "unsupported" },
    ...Array.from({ length: 63 }, (_, i) => ({ formatId: `format-${String(i + 1).padStart(2, "0")}`, callability: "unsupported" as const })),
  ] };
  const view = await mount();
  try {
    await view.emit(event("lease-1", 1, 1, complete([], status({ layoutHint: full }))));
    const accessible = view.rootToggle().getAttribute("aria-description")!;
    for (const format of full.formats) expect(accessible).toContain(format.formatId);
    expect(view.dom.container.querySelector(".storage-browser-summary")!.textContent).toContain("format-63");
    expect(view.opened).toEqual([]);
  } finally { await view.dom.dispose(); }
});

function snapshot(state: BrowserViewStatus): StorageBrowserSnapshot {
  const item = event("lease-1", 1, 1, complete([entry("one")], state));
  const projection = applyBrowserEvent(createBrowserProjection({ lease: "lease-1", epoch: 1 }), item, encodedBytes(item)).state;
  return { rootId: "root-1", directories: new Map([[STORAGE_BROWSER_ROOT, {
    key: STORAGE_BROWSER_ROOT, parentKey: null, phase: "observed", projection,
    failure: null, advancing: false, navigationFailure: null, updateFailure: null,
  }]]), expanded: new Map(), focus: null, selection: null, notice: null, noticeSerial: 0, halted: null };
}

test("reported observations use source-neutral copy and More distinguishes retained windows from resumable listing", () => {
  expect(messages["storageBrowser.summary.serverReported"]).toBe("as the source reported");
  expect(messages["storageBrowser.serverReportedEmpty"]).toBe("The source reported no items.");
  for (const restartRequired of [false, true]) {
    const state = withNavigation(status({ coverage: { ...status().coverage,
      traversal: { kind: "partial", reason: "entries", restartRequired },
    } }), { next: "next-native-window" });
    const rows = flattenStorageBrowser(snapshot(state));
    const more = rows.find((row) => row.kind === "action" && row.action === "showMore");
    if (more?.kind !== "action" || !more.label.detail) throw new Error("missing More detail");
    expect(more.label.detail.message).toBe(restartRequired ? "storageBrowser.moreObserved" : "storageBrowser.morePaused");
    expect(more.action).toBe("showMore");
    expect(more.height).toBe(22);
    const helper = formatStorageBrowserFact(more.label.detail, t, createFormatters("en"));
    if (restartRequired) { expect(helper).toContain("already observed items"); expect(helper).not.toContain("continues it"); }
    else expect(helper).toContain("continues it");
  }
  expect(committedLayoutHint(undefined)).toBeUndefined();
});

test("the remote Mock fixture carries valid hints only after its own listing and adds no recognition candidates", async () => {
  const previous = cloneBrowserConnectionRegistry();
  const fixtureConnection = { connectionId: "connection.layout.ftps", connectionRevision: "revision.layout.1", displayName: "Layout",
    presentationOrder: 0, access: { protocol: "ftps", config: { schemaVersion: 1, host: "ftp.example.test", port: 21, mode: "explicit", username: "viewer" } },
    credentialBindingId: "binding.layout.1", credentialSource: { kind: "vaultStatic" }, availability: "unchecked",
    certificateTrust: { host: "ftp.example.test", port: 21, fingerprint: Array.from({ length: 32 }, () => "AA").join(":"),
      facts: { subjectAlternativeNames: [], unshownAlternativeNames: 0 }, trustEpoch: 1, confirmedAtUnixMs: 1_700_000_000_000 },
  } as const;
  replaceBrowserConnectionRegistry({ ...previous, connections: [fixtureConnection], mountedRoots: [{
    mountId: "mount.layout", connectionId: fixtureConnection.connectionId, displayName: "Layout",
    root: { protocol: "ftps", config: { absolutePath: "/layouts" } },
  }] });
  const events: ReturnType<typeof decodeBrowserEvent>["event"][] = [];
  const queue: (() => void)[] = [];
  const port = createStorageBrowserMockPort({ layoutHints: true, schedule: (action) => queue.push(action) });
  const off = port.subscribe((payload) => events.push(decodeBrowserEvent(payload).event));
  const controller = createStorageBrowserController({ port, rootId: "mock-ftps-root-mount-layout", windowRows: 50 });
  try {
    // The fixture uses the same explicit mock Root references as the native facade stand-in.
    controller.start(); await settle();
    for (let i = 0; i < 200 && queue.length; i += 1) { queue.shift()!(); await settle(); }
    const root = controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.projection;
    if (!root) throw new Error("missing mock Root projection");
    expect(root?.status?.layoutHint).toEqual(SINGLE);
    const layouts = projectionRows(root).filter((item) => item.name.display.startsWith("layout-"));
    expect(layouts).toHaveLength(3);
    expect(layouts.every((item) => item.recognition.kind === "notTarget")).toBe(true);
    const ambiguous = layouts.find((item) => item.name.display === "layout-ambiguous")!;
    controller.toggleDirectory(STORAGE_BROWSER_ROOT, ambiguous.displayId);
    await settle();
    for (let i = 0; i < 200 && queue.length; i += 1) { queue.shift()!(); await settle(); }
    const child = controller.getSnapshot().directories.get(childDirectoryKey(STORAGE_BROWSER_ROOT, ambiguous.displayId));
    expect(committedLayoutHint(child)).toEqual({ formats: [
      { formatId: "delta", callability: "unsupported" }, { formatId: "iceberg", callability: "unsupported" },
    ] });
    const completeEvent = events.find((value) => value.body.kind === "snapshot" && value.body.snapshot.kind === "complete");
    expect(completeEvent).toBeDefined();
  } finally { controller.dispose(); off(); replaceBrowserConnectionRegistry(previous); }
});
