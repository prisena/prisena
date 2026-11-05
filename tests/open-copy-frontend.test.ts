import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import {
  OPEN_COPY_FAILURE_MESSAGES, openCopyFailureKey, storageBrowserCopyServer,
  storageBrowserFileAction, storageBrowserOpensFiles,
} from "../src/components/explorer/storageBrowserRows";
import { storageBrowserEntryContextMenuEntries } from "../src/components/explorer/explorerContextMenu";
import { openDroppedWorkspaceEntry } from "../src/components/workbench/DocumentTabSplitDrag";
import {
  browserMockCopyEvents, browserOpenStorageCopy, browserMountedWorkspaceRoots,
  browserSessions, rememberBrowserStorageView, forgetBrowserStorageView,
} from "../src/api/browserFixtures";
import { browserOpen, browserOpenSnapshots, cancelBrowserRequest } from "../src/api/browserOpenRequests";
import { validateFormatJobEvent } from "../src/generated/wire/validators";
import { interpolate, messages, type MessageKey } from "../src/i18n";
import type { BrowserOpenSelection, OpenCopyFailureCode, RemoteRootFacts } from "../src/generated/wire/types";
import type { StorageBrowserOpenOptions, WorkspaceRoot } from "../src/types";
import { entry } from "./workspace-browser-fixtures";

const limit = 4_096;
const remote = (transport: RemoteRootFacts["transport"] = "sshPinnedHostKey", fileOpen: RemoteRootFacts["fileOpen"] = { kind: "copy", limitBytes: limit }): RemoteRootFacts => ({
  connectionId: "connection", connectionName: "Server", connectionRevision: "revision", mountId: "mount", transport, fileOpen,
});
const root = (facts = remote()): WorkspaceRoot => ({
  kind: "remoteDirectory", rootId: "root", displayName: "Exports",
  displayPath: "sftp://browse@server.example.test:22/exports", remote: facts,
});
const parquet = (size: number | undefined = 2_048) => entry("file", "example.parquet", {
  kind: "file", ...(size === undefined ? {} : { size }),
  recognition: { kind: "candidates", candidates: [{ formatId: "parquet", callability: "unknown" }] },
});
const selection: BrowserOpenSelection = { kind: "currentNameBinding", view: { lease: "lease", epoch: 1 }, displayId: "file" };
const t = (key: MessageKey, params?: Record<string, string | number>) => interpolate(messages[key], params);

describe("Open Copy admission in the Explorer (B-R23 presentation)", () => {
  test("the native Root profile and selected generated source declarations decide the action", () => {
    for (const transport of ["sshPinnedHostKey", "ftpsPinnedCertificate"] as const) {
      const copy = root(remote(transport));
      expect(storageBrowserOpensFiles(copy)).toBe(true);
      expect(storageBrowserFileAction(copy, parquet())).toMatchObject({ kind: "copy", disabled: false, copy: { limitBytes: limit } });
      expect(storageBrowserFileAction(root(remote(transport, { kind: "none" })), parquet())).toBeNull();
    }
    const local: WorkspaceRoot = { kind: "localDirectory", rootId: "local", displayName: "Data", displayPath: "/data" };
    expect(storageBrowserFileAction(local, parquet())?.kind).toBe("direct");
    expect(storageBrowserFileAction(root(remote("httpsSystemTrust", { kind: "direct" })), parquet())?.kind).toBe("direct");
    expect(storageBrowserFileAction(root(remote("httpsSystemTrust")), parquet())).toBeNull();
    expect(storageBrowserFileAction(root(), parquet(), [{ formatId: "parquet", targetShape: "file", sources: ["remote", "localFile"] }])).toBeNull();
    expect(storageBrowserFileAction(root(), parquet(), [{ formatId: "other", targetShape: "file", sources: ["capturedCopy"] }])).toBeNull();
    expect(storageBrowserFileAction(root(), parquet(), [{ formatId: "parquet", targetShape: "directory", sources: ["capturedCopy"] }])).toBeNull();
    // Native recognizes remote names from declaration extensions (.parquet / .pq), without reading a body.
    expect(storageBrowserFileAction(root(), { ...parquet(), name: { display: "example.pq", rawHex: "6578616d706c652e7071" } })?.kind).toBe("copy");
    expect(storageBrowserFileAction(root(), entry("text", "notes.txt"))).toBeNull();
    for (const recognition of [{ kind: "notTarget" }, { kind: "checking" }] as const) {
      expect(storageBrowserFileAction(root(), { ...parquet(), recognition })).toBeNull();
    }
  });

  test("only regular files at or below the displayed cap can copy; the exact cap is echoed", () => {
    expect(storageBrowserFileAction(root(), parquet(limit))).toMatchObject({ disabled: false, copy: { limitBytes: limit } });
    expect(storageBrowserFileAction(root(), parquet(0))?.disabled).toBe(false);
    expect(storageBrowserFileAction(root(), parquet(limit + 1))).toMatchObject({
      disabled: true, disabledReason: { message: "storageBrowser.copy.tooLarge", params: {
        limit: { kind: "bytes", value: limit }, size: { kind: "count", value: limit + 1 },
      } },
    });
    const { size: _size, ...unknownSize } = parquet();
    expect(storageBrowserFileAction(root(), unknownSize)?.disabledReason?.message).toBe("storageBrowser.copy.failure.captureSizeUnavailable");
    for (const kind of ["directory", "prefix", "symlink", "unknown", "unsupported"] as const) {
      expect(storageBrowserFileAction(root(), { ...parquet(), kind })).toBeNull();
    }
  });

  test("the menu names Open Copy, describes disabled entries and cannot invoke one", () => {
    let opened = 0;
    const [item] = storageBrowserEntryContextMenuEntries({ action: storageBrowserFileAction(root(), parquet(limit + 1)),
      unavailable: false, description: "Larger than the 4.00 KiB copy limit", onOpen: () => { opened += 1; }, t });
    expect(item).toMatchObject({ kind: "action", label: "Open Copy", enabled: false, description: "Larger than the 4.00 KiB copy limit" });
    if (item.kind === "action") item.run();
    expect(opened).toBe(0);
  });

  test("the transfer heading can use only the Root's host:port display", () => {
    expect(storageBrowserCopyServer(root())).toBe("server.example.test:22");
    expect(storageBrowserCopyServer({ ...root(remote("ftpsPinnedCertificate")), displayPath: "ftps://partner@[2001:db8::1]:990/outbox" })).toBe("[2001:db8::1]:990");
    for (const displayPath of ["/private/tmp/copy", "file:///private/tmp/copy", "invalid", "https://server.test/"]) {
      expect(storageBrowserCopyServer({ ...root(), displayPath })).toBeUndefined();
    }
  });

  test("a Pane drop keeps copy consent and uses Browser admission at the chosen Pane", async () => {
    const calls: { selection: BrowserOpenSelection; options?: StorageBrowserOpenOptions }[] = [];
    const options: StorageBrowserOpenOptions = { copy: { limitBytes: limit }, sourceName: "example.parquet", copyServer: "server.example.test:22" };
    await openDroppedWorkspaceEntry({ rootId: "root", entryId: "file", storageOpen: { selection, options } }, {
      activateBrowserSelection: async (selection, options) => { calls.push({ selection, options }); },
    }, { targetPaneId: "pane-2", openToSide: true });
    expect(calls).toEqual([{ selection, options: { ...options, targetPaneId: "pane-2", openToSide: true } }]);
  });
});

test("every Rust OpenCopyFailureCode has catalog text; unknown codes fall back safely", () => {
  const schema = JSON.parse(readFileSync(new URL("../schemas/open-copy-failure-code.schema.json", import.meta.url), "utf8")) as { enum: OpenCopyFailureCode[] };
  expect(Object.keys(OPEN_COPY_FAILURE_MESSAGES).sort()).toEqual([...schema.enum].sort());
  for (const code of schema.enum) {
    const key = openCopyFailureKey(code);
    expect(key).toBe(OPEN_COPY_FAILURE_MESSAGES[code]);
    expect(messages[key].length).toBeGreaterThan(15);
    expect(messages[key]).not.toBe(code);
  }
  for (const unknown of ["newFailure", "constructor", "__proto__", ""]) expect(openCopyFailureKey(unknown)).toBe("storageBrowser.copy.failure.unknown");
});

test("the Mock emits submitted, exact copy byte readings, then opening or a typed failure", () => {
  const success = browserMockCopyEvents("mock-copy", 346_300);
  const failure = browserMockCopyEvents("mock-copy-fail", 346_300, true);
  for (const event of [...success, ...failure]) expect(validateFormatJobEvent(event)).toBe(true);
  expect(success[0].kind).toBe("submitted");
  expect(success.slice(1, -1).map((event) => event.kind === "progress" ? event.completed : null)).toEqual(["0", "86575", "173150", "346300"]);
  expect(success.at(-1)).toMatchObject({ kind: "progress", state: "running" });
  expect(failure.at(-1)).toMatchObject({ kind: "failed", code: "sourceChangedDuringCapture" });
});

test("the Mock copy uses the existing cancellation channel and waits for its drain", async () => {
  let report!: () => void;
  const reported = new Promise<void>((resolve) => { report = resolve; });
  let opened = false;
  const requestId = "mock-copy-cancel-test";
  const opening = browserOpen(requestId, async (control) => {
    control.event({ kind: "submitted", jobId: requestId });
    control.event({ kind: "progress", jobId: requestId, state: "copyingSource", completed: "1024", total: "2048" });
    report();
    await control.wait(10_000);
    opened = true;
  }, 0);
  await reported;
  expect(browserOpenSnapshots([requestId])[0]?.sourceCopyProgress).toMatchObject({ state: "copyingSource", completed: "1024", total: "2048" });
  expect(cancelBrowserRequest(requestId)).toBe("accepted");
  await expect(opening).rejects.toThrow("canceled");
  expect(browserOpenSnapshots([requestId])[0]?.status).toBe("canceled");
  expect(opened).toBe(false);
});

test("the Mock keeps copied bytes through counterless copy and Worker progress events", async () => {
  let report!: () => void;
  const reported = new Promise<void>((resolve) => { report = resolve; });
  const id = "copy-retained-final-bytes";
  const opening = browserOpen(id, async (control) => {
    control.event({ kind: "progress", jobId: id, state: "copyingSource", completed: "4096", total: "4096" });
    control.event({ kind: "progress", jobId: id, state: "copyingSource" });
    control.event({ kind: "progress", jobId: id, state: "running", completed: "3", total: "12" });
    report();
    await control.wait(10_000);
  }, 0);
  try {
    await reported;
    expect(browserOpenSnapshots([id])[0]?.sourceCopyProgress).toMatchObject({ state: "running", completed: "4096", total: "4096" });
  } finally { cancelBrowserRequest(id); await opening.catch(() => {}); }
});

for (const outcome of ["success", "failure"] as const) {
  test(`the Mock Open Copy ${outcome} traverses the copy stages and ${outcome === "success" ? "replays the recorded Document unchanged" : "publishes no Session"}`, async () => {
    const previousWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
    Object.defineProperty(globalThis, "window", { configurable: true, writable: true,
      value: { location: { search: "?storageBrowser=mock" } } });
    const mockRoot = root(remote("sshPinnedHostKey", { kind: "copy", limitBytes: 1_048_576 }));
    const previousRoot = browserMountedWorkspaceRoots.get(mockRoot.rootId);
    const view = { lease: `mock-copy-view-${outcome}`, epoch: 1 };
    const item = entry(`copy-${outcome}`, outcome === "success" ? "prisena-demo.parquet" : "copy-fails.parquet", {
      size: 346_300, recognition: parquet().recognition,
    });
    // The observation port retains exactly this view for Browser Open.
    rememberBrowserStorageView(mockRoot.rootId, view, [item]);
    browserMountedWorkspaceRoots.set(mockRoot.rootId, mockRoot);
    const before = new Set(browserSessions.keys());
    try {
      const requestId = `mock-copy-replay-${outcome}`;
      const opening = browserOpenStorageCopy({ kind: "currentNameBinding", view, displayId: item.displayId }, requestId, { limitBytes: 1_048_576 });
      if (outcome === "failure") {
        await expect(opening).rejects.toMatchObject({ code: "sourceChangedDuringCapture" });
        expect(new Set(browserSessions.keys())).toEqual(before);
        expect(browserOpenSnapshots([requestId])[0]?.status).toBe("failed");
      } else {
        const result = await opening;
        if (result.kind !== "opened") throw new Error("Expected a new copy");
        const overview = result.overview;
        const recording = JSON.parse(readFileSync(new URL("../test-data/mock/documents/parquet/captured-copy-open.json", import.meta.url), "utf8")) as { document: unknown; overview: { sourceRevision: string; sourcePath: string } };
        expect(recording.document).toEqual(overview.document);
        expect(overview.sourceRevision).toBe(recording.overview.sourceRevision);
        expect(overview.sourcePath).toBe(recording.overview.sourcePath);
        expect(browserOpenSnapshots([requestId])[0]?.sourceCopyProgress).toMatchObject({ state: "running", completed: "346300", total: "346300" });
      }
    } finally {
      for (const id of browserSessions.keys()) if (!before.has(id)) browserSessions.delete(id);
      if (previousRoot) browserMountedWorkspaceRoots.set(mockRoot.rootId, previousRoot);
      else browserMountedWorkspaceRoots.delete(mockRoot.rootId);
      forgetBrowserStorageView(view.lease);
      if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow);
      else Reflect.deleteProperty(globalThis, "window");
    }
  }, 10_000);
}

test("Open As remains generic and follows the native source gate for extensionless files", async () => {
  const { storageBrowserOpenAsFormats } = await import("../src/components/explorer/storageBrowserRows");
  const unknown = entry("opaque", "opaque", { kind: "file", recognition: { kind: "notTarget" } });
  const unavailable = root(remote("hdfsGssapiPrivacy", { kind: "none" }));
  expect(storageBrowserOpenAsFormats(unavailable, unknown)).toEqual([]);
  expect(storageBrowserFileAction(unavailable, unknown)).toBeNull();
  // Direct is a native fact for a qualified profile; the frontend grants none.
  const direct = root(remote("hdfsGssapiPrivacy", { kind: "direct" }));
  const choices = storageBrowserOpenAsFormats(direct, unknown);
  expect(choices.some((manifest) => manifest.formatId === "parquet")).toBe(true);
  expect(choices.every((manifest) => manifest.targetShape === "file" && manifest.sources.some((source) => source === "readerRange"))).toBe(true);
  expect(storageBrowserFileAction(direct, unknown)?.kind).toBe("direct");
  expect(storageBrowserOpenAsFormats(direct, { ...unknown, kind: "directory" })).toEqual([]);
  let opened = 0;
  const menu = storageBrowserEntryContextMenuEntries({ action: null, unavailable: false, description: "", onOpen: () => {},
    openAs: [{ id: "explicit", label: "Selected format", run: () => { opened += 1; } }], t });
  expect(menu).toHaveLength(1);
  if (menu[0].kind !== "submenu" || menu[0].entries[0].kind !== "action") throw new Error("Open As submenu is required");
  menu[0].entries[0].run();
  expect(opened).toBe(1);
  const disabled = storageBrowserEntryContextMenuEntries({ action: null, unavailable: true, description: "", onOpen: () => {},
    openAs: [{ id: "explicit", label: "Selected format", run: () => { opened += 1; } }], t });
  if (disabled[0].kind !== "submenu" || disabled[0].entries[0].kind !== "action") throw new Error("Disabled Open As submenu is required");
  disabled[0].entries[0].run();
  expect(opened).toBe(1);
});
