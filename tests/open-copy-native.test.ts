import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { createNativeInspectorApi } from "../src/api/nativeInspectorApi";
import type { HostCopyProtocol, HostSessionSourceAccess, SourceAcceptance } from "../src/generated/wire/types";
import { createFakeHost, completeNativeCapabilities, type FakeHostScript } from "./nativeHostFake";
import { entry } from "./workspace-browser-fixtures";

const recorded = JSON.parse(readFileSync(new URL("../test-data/mock/documents/parquet/captured-copy-open.json", import.meta.url), "utf8")) as {
  overview: { sourceRevision: string; fileSize: number };
};
const limitBytes = 512 * 1024 * 1024;
const selection = { kind: "currentNameBinding", displayId: "file", view: { lease: "lease-copy", epoch: 1 } } as const;
const facts = (protocol: HostCopyProtocol): Extract<HostSessionSourceAccess, { kind: "capturedCopy" }> => ({
  kind: "capturedCopy", protocol, sizeBytes: recorded.overview.fileSize,
  contentRevision: recorded.overview.sourceRevision, lengthBasis: "exact",
});

function setup(protocol: HostCopyProtocol = "sftp", overrides: Partial<FakeHostScript> = {}) {
  const root = { kind: "remoteDirectory", rootId: "root-copy", displayName: "Exports", displayPath: `${protocol}://server.test:22/exports`,
    remote: { connectionId: "connection-copy", connectionName: "Server", connectionRevision: "revision-copy", mountId: "mount-copy",
      transport: protocol === "sftp" ? "sshPinnedHostKey" : "ftpsPinnedCertificate", fileOpen: { kind: "copy", limitBytes } },
  } as const;
  const host = createFakeHost({
    openingSourceAccess: { kind: "capturedCopy", protocol, limitBytes },
    command: (command) => {
      if (command === "get_window_workspace_root") return root;
      if (command === "describe_browser_selection") return { root: root.rootId, entry: entry("file", "prisena-demo.parquet", {
        size: recorded.overview.fileSize,
        recognition: { kind: "candidates", candidates: [{ formatId: "parquet", callability: "unknown" }] },
      }) };
      throw new Error(`Unexpected command ${command}`);
    },
    job: () => ({ privatePayload: recorded, sourceAccess: facts(protocol) }),
    ...overrides,
  });
  const native = createNativeInspectorApi({ capabilities: completeNativeCapabilities, transport: host.transport, channel: host.channel });
  return { host, native };
}

describe("typed Open Copy admission (WP12f / WP12g)", () => {
  for (const protocol of ["sftp", "ftps"] as const) test(`${protocol}: complete access facts come from the attachment`, async () => {
    const { host, native } = setup(protocol);
    const opened = await native.activateBrowserSelection(selection, `copy-${protocol}`, { limitBytes });
    expect(opened.kind).toBe("opened");
    if (opened.kind !== "opened") throw new Error("Expected a new copy");
    expect(opened.overview.sourceAccess).toEqual(facts(protocol));
    expect(host.attachment(opened.overview.sessionId)?.sourceAccess).toEqual(facts(protocol));
    expect(host.commands().filter((command) => command === "dispatch_format_operation")).toHaveLength(1);
  });

  for (const command of ["accept_browser_entry_source", "reopen_session_source"] as const) {
    test(`${command}: focusSession returns the existing handle without a dispatch or close`, async () => {
      let focused: Extract<SourceAcceptance, { kind: "focusSession" }> | undefined;
      const { host, native } = setup("sftp", { sourceAcceptance: (actual) => actual === command ? focused : undefined });
      const first = await native.activateBrowserSelection(selection, "copy-first", { limitBytes });
      if (first.kind !== "opened") throw new Error("Expected a first copy");
      const attachment = host.attachment(first.overview.sessionId);
      if (!attachment) throw new Error("Missing attached Session");
      focused = { kind: "focusSession", attachment };
      const jobCount = host.jobs.size;
      const result = command === "accept_browser_entry_source"
        ? await native.activateBrowserSelection(selection, "copy-focus", { limitBytes })
        : await native.openLatestRevision(first.overview.sessionId, "copy-focus");
      expect(result).toEqual(focused);
      expect(host.jobs.size).toBe(jobCount);
      expect(host.commands()).not.toContain("close_format_session");
      expect(await native.cancelOpenRequest("copy-focus")).toBe("tooLate");
      expect(native.hasSession(first.overview.sessionId)).toBe(true);
    });
  }

  test("Copy Again gets a fresh source and Session while the original remains live", async () => {
    const { host, native } = setup();
    const first = await native.activateBrowserSelection(selection, "copy-original", { limitBytes });
    if (first.kind !== "opened") throw new Error("Expected a first copy");
    const before = host.attachment(first.overview.sessionId);
    const again = await native.openLatestRevision(first.overview.sessionId, "copy-again");
    if (again.kind !== "opened") throw new Error("Copy Again must capture anew");
    expect(again.overview.sessionId).not.toBe(first.overview.sessionId);
    expect(host.attachment(again.overview.sessionId)?.sourceReference).not.toBe(before?.sourceReference);
    expect(host.attachment(first.overview.sessionId)).toBe(before);
    expect(native.hasSession(first.overview.sessionId)).toBe(true);
  });

  test("a failed Opening cannot dispatch again; retry re-accepts a fresh id", async () => {
    let attempts = 0;
    const { host, native } = setup("sftp", { job: () => ++attempts === 1
      ? { failureCode: "sourceChangedDuringCapture" }
      : { privatePayload: recorded, sourceAccess: facts("sftp") } });
    await expect(native.activateBrowserSelection(selection, "copy-failed", { limitBytes })).rejects.toMatchObject({ code: "sourceChangedDuringCapture" });
    await expect(native.activateBrowserSelection(selection, "copy-failed", { limitBytes })).rejects.toThrow("cannot be reused");
    const retried = await native.activateBrowserSelection(selection, "copy-retried", { limitBytes });
    expect(retried.kind).toBe("opened");
    expect(host.calls.filter((call) => call.command === "accept_browser_entry_source").map((call) => (call.args?.request as { openRequestId: string }).openRequestId))
      .toEqual(["copy-failed", "copy-retried"]);
    expect(host.jobs.size).toBe(2);
  });
});
