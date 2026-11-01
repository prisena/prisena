import { describe, expect, spyOn, test } from "bun:test";
import { readFileSync } from "node:fs";
import { inspectorApi } from "../src/api";
import { FormatJobFailure } from "../src/api/formatOperation";
import { decodeOpenDocument } from "../src/formats/frontend/documentModel";
import type { HostCopyProtocol, SourceAcceptance } from "../src/generated/wire/types";
import { RevisionAccountPage } from "../src/components/revision/RevisionAccountPage";
import { revisionScheme } from "../src/components/revision/revisionRows";
import { capturedCopyAccessKey, COPY_ACCESS_LABELS, COPY_LENGTH_LABELS } from "../src/workbench/sourceAccessPresentation";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import type { DocumentOverview, SourceOpenResult } from "../src/types";
import { driveWorkspaceSources } from "./workspaceFixtures";
import { fileTabBinding, sessionBinding } from "./sessionFixtures";
import { englishMarkup } from "./markupQueries";
import { installWindowStub, paneOf, renderWorkbench } from "./workbenchFixtures";

const recorded: unknown = JSON.parse(readFileSync(new URL("../test-data/mock/documents/parquet/captured-copy-open.json", import.meta.url), "utf8"));
const template = decodeOpenDocument(recorded, { targetKind: "parquetFile" });
const worker = { workerGroupId: "prisena.plugin.parquet.v1", entryReference: "worker-entry-test", epochReference: "worker-entry-test:1" };
const selection = { kind: "currentNameBinding", displayId: "copy-file", view: { lease: "copy-view", epoch: 1 } } as const;
const options = { copy: { limitBytes: 512 * 1024 * 1024 }, copyServer: "server.test:22", sourceName: "prisena-demo.parquet", targetKind: "parquetFile" } as const;
function overview(protocol: HostCopyProtocol = "sftp", sessionId = "copy-original"): DocumentOverview {
  return { ...template, sessionId, worker, sourceAccess: { kind: "capturedCopy", protocol,
    contentRevision: template.sourceRevision, sizeBytes: template.fileSize!, lengthBasis: "exact" } };
}
function opened(state: InspectorWorkspaceState, value: DocumentOverview) {
  return reduce(state, { type: "session/opened", placement: "current", session: { overview: value, openedAt: "2026-11-01T00:00:00Z" } });
}
function focus(value: DocumentOverview): Extract<SourceAcceptance, { kind: "focusSession" }> {
  const access = value.sourceAccess;
  if (access?.kind !== "capturedCopy") throw new Error("Expected copy facts");
  return { kind: "focusSession", attachment: { sessionHandle: value.sessionId, sourceReference: "copy-source",
    worker, sourceAccess: access } };
}

describe("typed copy presentation", () => {
  for (const protocol of ["sftp", "ftps"] as const) test(`${protocol}: File Tab, Document, Properties and Revision identify a copy`, () => {
    const value = overview(protocol);
    const session = sessionBinding({ overview: value, tab: fileTabBinding(value) });
    const previousWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
    installWindowStub();
    try {
      const html = renderWorkbench([paneOf(session)]);
      expect(html).toContain(protocol === "sftp" ? "Copy · SFTP" : "Copy · FTPS");
      expect(html).toContain('aria-label="Copy Again"');
      expect(html).not.toContain('aria-label="Open Latest Revision"');
      expect(html).not.toContain("ETag-conditioned");
      const revision = englishMarkup(<RevisionAccountPage session={session} />);
      expect(revision).toContain("Content SHA-256 of the captured copy");
      expect(revision).toContain("not an ETag or a local file stamp");
      expect(revision).toContain(value.sourceRevision);
      expect(revision).not.toContain("Local file stamp");
      expect(revision).not.toContain("Remote object under a Connection");
      expect(revisionScheme(value)).toBe("capturedCopy");
    } finally {
      if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow);
      else Reflect.deleteProperty(globalThis, "window");
    }
  });

  test("a sha256 Revision or SFTP path cannot classify a Session as a copy", () => {
    const direct = { ...overview(), sourceAccess: { kind: "local" } } as const;
    expect(capturedCopyAccessKey(direct.sourceAccess)).toBeNull();
    expect(revisionScheme(direct)).toBe("localFileStamp");
    expect(capturedCopyAccessKey(overview("ftps").sourceAccess)).toBe("storageBrowser.copy.accessFtps");
  });

  test("protocol and length labels cover their generated enums", () => {
    const schema = JSON.parse(readFileSync(new URL("../schemas/source-acceptance.schema.json", import.meta.url), "utf8")) as {
      definitions: { HostCopyProtocol: { enum: string[] } };
    };
    expect(Object.keys(COPY_ACCESS_LABELS).sort()).toEqual([...schema.definitions.HostCopyProtocol.enum].sort());
    expect(Object.keys(COPY_LENGTH_LABELS).sort()).toEqual(["exact", "streamEnd"]);
  });
});

describe("source acceptance and retry through the real controller", () => {
  for (const path of ["explorer", "reopen"] as const) test(`${path}: focusSession activates its exact handle without republishing`, async () => {
    const value = overview();
    const state = opened(opened(createInspectorWorkspaceState(), value), overview("sftp", "other-copy"));
    const initialize: string[] = [];
    const h = driveWorkspaceSources(state, async (id) => { initialize.push(id); });
    const close = spyOn(inspectorApi, "closeInspectionSession").mockResolvedValue(true);
    const api = path === "explorer"
      ? spyOn(inspectorApi, "activateBrowserSelection").mockResolvedValue(focus(value))
      : spyOn(inspectorApi, "openLatestRevision").mockResolvedValue(focus(value));
    try {
      if (path === "explorer") await h.actions.activateBrowserSelection(selection, options);
      else await h.actions.openLatestRevision("other-copy", "current");
      expect(h.state().panes["pane-1"].activeTabId).toBe(value.sessionId);
      expect(Object.keys(h.state().sessions)).toHaveLength(2);
      expect(Object.values(h.state().tabs).some((tab) => tab.kind === "opening")).toBe(false);
      expect(h.state().sessions[value.sessionId]).toBe(state.sessions[value.sessionId]);
      expect(initialize).toEqual([]);
      expect(close).not.toHaveBeenCalled();
    } finally { api.mockRestore(); close.mockRestore(); }
  });

  test("canceling a late focus response cannot close the borrowed Session", async () => {
    const value = overview();
    const h = driveWorkspaceSources(opened(createInspectorWorkspaceState(), value));
    let reply!: (value: SourceOpenResult) => void;
    const api = spyOn(inspectorApi, "activateBrowserSelection").mockImplementation(() => new Promise((resolve) => { reply = resolve; }));
    const cancel = spyOn(inspectorApi, "cancelOpenRequest").mockResolvedValue("accepted");
    const close = spyOn(inspectorApi, "closeInspectionSession").mockResolvedValue(true);
    try {
      const pending = h.actions.activateBrowserSelection(selection, options);
      const id = Object.keys(h.state().openAttempts)[0];
      await h.actions.cancelCurrentOpenAttempt(id, true);
      reply(focus(value));
      await pending;
      expect(h.state().sessions[value.sessionId]).toBeDefined();
      expect(Object.keys(h.state().openAttempts)).toEqual([]);
      expect(close).not.toHaveBeenCalled();
    } finally { api.mockRestore(); cancel.mockRestore(); close.mockRestore(); }
  });

  test("Copy Again keeps the old Session unchanged, and a refused retry gets a new id", async () => {
    const value = overview();
    const h = driveWorkspaceSources(opened(createInspectorWorkspaceState(), value));
    const original = h.state().sessions[value.sessionId];
    const ids: string[] = [];
    const api = spyOn(inspectorApi, "openLatestRevision").mockImplementation(async (_sessionId, id) => {
      ids.push(id);
      if (ids.length === 1) throw new Error("Native source refusal", { cause: JSON.stringify({
        code: "invalidAuthority", subject: "capturedCopy",
        operationFailure: { code: "connectionChanged", subject: "capturedCopy", detailOmitted: false },
      }) });
      return { kind: "opened", overview: overview("sftp", "copy-again") };
    });
    try {
      await h.actions.openLatestRevision(value.sessionId, "current");
      const failed = Object.values(h.state().tabs).find((tab) => tab.kind === "opening");
      expect(failed?.kind === "opening" ? failed.failure : null).toContain("current Root in Explorer");
      expect(h.state().sessions[value.sessionId]).toBe(original);
      if (!failed) throw new Error("Missing failed Opening Tab");
      await h.actions.retryFailedOpen(failed.id);
      expect(ids).toHaveLength(2);
      expect(ids[1]).not.toBe(ids[0]);
      expect(h.state().sessions[value.sessionId]).toBe(original);
      expect(h.state().sessions["copy-again"]).toBeDefined();
      expect(h.state().sessions[value.sessionId]?.successorSessionId).toBeNull();
    } finally { api.mockRestore(); }
  });

  test("Explorer retry re-accepts copy consent using a fresh openRequestId", async () => {
    const h = driveWorkspaceSources(createInspectorWorkspaceState());
    const ids: string[] = [];
    const api = spyOn(inspectorApi, "activateBrowserSelection").mockImplementation(async (selected, id, copy) => {
      expect(selected).toEqual(selection);
      expect(copy).toEqual(options.copy);
      ids.push(id);
      if (ids.length === 1) throw new FormatJobFailure("copy-job", "failed", "captureIncomplete");
      return { kind: "opened", overview: overview() };
    });
    try {
      await h.actions.activateBrowserSelection(selection, options);
      const failed = Object.values(h.state().tabs).find((tab) => tab.kind === "opening");
      if (!failed) throw new Error("Missing failed Opening");
      await h.actions.retryFailedOpen(failed.id);
      expect(ids).toHaveLength(2);
      expect(ids[1]).not.toBe(ids[0]);
      expect(Object.keys(h.state().sessions)).toEqual(["copy-original"]);
    } finally { api.mockRestore(); }
  });
});
