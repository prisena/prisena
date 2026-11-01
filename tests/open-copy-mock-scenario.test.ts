import { expect, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { browserSessions, cloneBrowserConnectionRegistry, replaceBrowserConnectionRegistry } from "../src/api/browserFixtures";
import { validateSourceAcceptance } from "../src/generated/wire/validators";
import { createStorageBrowserMockPort } from "../src/workbench/storageBrowserMock";
import { createStorageBrowserController, STORAGE_BROWSER_ROOT } from "../src/workbench/useStorageBrowser";
import { projectionRows } from "../src/workbench/workspaceBrowserReducer";
import { settle } from "./workspace-browser-port";

for (const protocol of ["sftp", "ftps"] as const) test(`${protocol}: the openCopy URL binds a trusted Root, lists files, focuses and copies again`, async () => {
  const previousWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
  const registry = cloneBrowserConnectionRegistry();
  const priorSessions = new Set(browserSessions.keys());
  Object.defineProperty(globalThis, "window", { configurable: true, writable: true, value: {
    location: { search: `?storageBrowser=mock&storageBrowserScenario=openCopy&openCopyProtocol=${protocol}` },
  } });
  const queue: (() => void)[] = [];
  const root = await inspectorApi.getWindowWorkspaceRoot();
  if (!root || root.remote?.fileOpen.kind !== "copy") throw new Error("The scenario did not bind a copy Root");
  const port = createStorageBrowserMockPort({ scenario: "openCopy", schedule: (run) => { queue.push(run); } });
  const controller = createStorageBrowserController({ rootId: root.rootId, port, windowRows: 50 });
  try {
    const seeded = cloneBrowserConnectionRegistry();
    const sftp = seeded.connections.find((item) => item.connectionId === "connection.mock.sftp");
    const ftps = seeded.connections.find((item) => item.connectionId === "connection.mock.ftps");
    expect(sftp?.hostKeyTrust).toBeDefined();
    expect(sftp?.hostKeyObservation).toBeUndefined();
    expect(ftps?.certificateTrust).toBeDefined();
    expect(ftps?.certificateObservation).toBeUndefined();
    expect(root.remote.transport).toBe(protocol === "sftp" ? "sshPinnedHostKey" : "ftpsPinnedCertificate");
    controller.start();
    await settle();
    while (queue.length > 0) { queue.shift()!(); await settle(); }
    const projection = controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.projection;
    if (!projection) throw new Error("The scenario did not list its Root");
    const entries = projectionRows(projection);
    expect(entries.map((entry) => entry.name.display)).toContain("copy-fails.parquet");
    expect(entries.map((entry) => entry.name.display)).toContain("too-large.parquet");
    const file = entries.find((entry) => entry.name.display === "prisena-demo.parquet");
    if (!file) throw new Error("Missing copy example");
    const selection = controller.openSelection(STORAGE_BROWSER_ROOT, file.displayId);
    if (!selection) throw new Error("Missing Browser intention");
    const copy = { limitBytes: root.remote.fileOpen.limitBytes };
    const first = await inspectorApi.activateBrowserSelection(selection, `mock-scenario-${protocol}-first`, copy);
    if (first.kind !== "opened") throw new Error("Expected a fresh copy");
    expect(first.overview.sourceAccess).toMatchObject({ kind: "capturedCopy", protocol, contentRevision: first.overview.sourceRevision });
    const original = browserSessions.get(first.overview.sessionId);
    const count = browserSessions.size;
    const focused = await inspectorApi.activateBrowserSelection(selection, `mock-scenario-${protocol}-focus`, copy);
    expect(focused.kind).toBe("focusSession");
    expect(validateSourceAcceptance(focused)).toBe(true);
    if (focused.kind !== "focusSession") throw new Error("Expected a focus hit");
    expect(focused.attachment.sessionHandle).toBe(first.overview.sessionId);
    expect(browserSessions.size).toBe(count);
    const again = await inspectorApi.openLatestRevision(first.overview.sessionId, `mock-scenario-${protocol}-again`);
    if (again.kind !== "opened") throw new Error("Copy Again must capture anew");
    expect(again.overview.sessionId).not.toBe(first.overview.sessionId);
    expect(again.overview.sourceAccess).toEqual(first.overview.sourceAccess);
    expect(browserSessions.get(first.overview.sessionId)).toBe(original);
    await inspectorApi.removeWorkspaceRoot(root.rootId);
    await expect(inspectorApi.openLatestRevision(first.overview.sessionId, `mock-scenario-${protocol}-refused`)).rejects.toThrow("connectionChanged");
    expect(browserSessions.get(first.overview.sessionId)).toBe(original);
  } finally {
    controller.dispose();
    for (const id of browserSessions.keys()) if (!priorSessions.has(id)) browserSessions.delete(id);
    replaceBrowserConnectionRegistry(registry);
    if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow);
    else Reflect.deleteProperty(globalThis, "window");
  }
}, 15_000);
