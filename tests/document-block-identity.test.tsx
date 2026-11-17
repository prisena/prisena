import { operationFailureFromError } from "../src/api/operationFailure";
import { describe, expect, test } from "bun:test";
import { decodeDocumentPage, decodeOpenDocument } from "../src/formats/frontend/documentModel";
import { renderToStaticMarkup } from "react-dom/server";
import { DocumentRenderer } from "../src/components/document/DocumentRenderer";
import { resolveDocumentPage } from "../src/formats/frontend/documentModel";
import { I18nProvider } from "../src/i18n";
import type { DocumentBlock, DocumentOverview, DocumentPage, DocumentRowsWindow, DocumentSessionView } from "../src/types";
import { documentRowsKey } from "../src/workbench/documentState";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "../src/workbench/workspaceReducer";
import { csvDocument, recordedRows } from "./documentFixtures";
import { createPresentationMemory, type PresentationMemory } from "../src/shared/presentationMemory";

const PAGE_ID = "subject";
type RowsBlock = Extract<DocumentBlock, { readonly type: "rows" }>;
const rowsBlock = (scope: string): RowsBlock => ({
  type: "rows", title: `Rows ${scope}`, tool: "none",
  operation: { functionId: "csv.preview", request: { scope } },
});

function overview(blocks: readonly DocumentBlock[]): DocumentOverview {
  return decodeOpenDocument({
    ...csvDocument.open as object,
    document: {
      schemaVersion: "prisena-inspection-document-v1", title: "Synthetic document", outline: [],
      pages: [{ id: PAGE_ID, title: "Subject", breadcrumbs: [], blocks }],
    },
  }, { targetKind: "csvFile", sourceAccess: { kind: "local" } });
}

function page(blocks: readonly DocumentBlock[]): DocumentPage {
  return decodeDocumentPage({
    schemaVersion: "prisena-document-page-v1",
    page: { id: PAGE_ID, title: "Subject", breadcrumbs: [], blocks },
  }, PAGE_ID);
}

/** A synthetic plugin's scopes, using a real decoded frame as a window fixture. */
const windowA: DocumentRowsWindow = {
  ...recordedRows(csvDocument, { functionId: "csv.preview", request: {} }),
  notes: ["Synthetic window A"],
};

function opened(blocks: readonly DocumentBlock[]) {
  const source = overview(blocks);
  let state = inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
    type: "session/opened", placement: "current",
    session: { overview: source, openedAt: "2026-10-02T00:00:00Z" },
  });
  const sessionId = source.sessionId;
  const tabId = Object.keys(state.tabs)[0]!;
  const dispatch = (action: InspectorWorkspaceAction) => { state = inspectorWorkspaceReducer(state, action); };
  const tab = () => {
    const current = state.tabs[tabId]!;
    if (current.kind !== "file") throw new Error("Expected a File Tab");
    return current;
  };
  const replace = (blocks: readonly DocumentBlock[]) => {
    dispatch({ type: "document/page-started", sessionId, pageId: PAGE_ID, requestId: "page-replacement", detail: true });
    dispatch({ type: "document/page-loaded", sessionId, pageId: PAGE_ID, requestId: "page-replacement", page: page(blocks) });
  };
  return { sessionId, tabId, dispatch, tab, replace };
}

describe("Document block identity across whole-page replacement", () => {
  test.each(["before", "after"] as const)("never shows A's window under B when A settles %s the blocks move", (settles) => {
    const subject = opened([rowsBlock("A"), rowsBlock("B")]);
    const request = { sessionId: subject.sessionId, tabId: subject.tabId, key: documentRowsKey(PAGE_ID, 0), requestId: "rows-A" };
    subject.dispatch({ type: "document/rows-started", ...request, offset: 0, limit: 50 });
    if (settles === "before") subject.dispatch({ type: "document/rows-loaded", ...request, data: windowA });
    subject.replace([rowsBlock("B"), rowsBlock("A")]);
    if (settles === "after") subject.dispatch({ type: "document/rows-loaded", ...request, data: windowA });

    // Position zero is now B. A's earlier reply cannot become B's evidence.
    expect(subject.tab().rows[documentRowsKey(PAGE_ID, 0)]).toBeUndefined();
    expect(subject.tab().rows[documentRowsKey(PAGE_ID, 1)]).toBeUndefined();
  });

  test("fences a pending window when its block is removed, including its later success and failure", () => {
    const subject = opened([rowsBlock("A")]);
    const request = { sessionId: subject.sessionId, tabId: subject.tabId, key: documentRowsKey(PAGE_ID, 0), requestId: "removed-A" };
    subject.dispatch({ type: "document/rows-started", ...request, offset: 0, limit: 50 });
    expect(subject.tab().rows[request.key]?.loading).toBe(true);

    subject.replace([]);
    const afterRemoval = subject.tab();
    expect(afterRemoval.rows[request.key]).toBeUndefined();
    subject.dispatch({ type: "document/rows-loaded", ...request, data: windowA });
    expect(subject.tab()).toBe(afterRemoval);
    subject.dispatch({ type: "document/rows-failed", ...request, error: operationFailureFromError("Late failure for the removed block") });
    expect(subject.tab()).toBe(afterRemoval);
  });

  test("clears every File Tab of the replaced Session while leaving another Session untouched", () => {
    const source = overview([rowsBlock("A"), rowsBlock("B")]);
    let state = createInspectorWorkspaceState(source, undefined, [], "2026-10-22T00:00:00.000Z");
    const sessionId = source.sessionId;
    const original = Object.values(state.tabs).find((tab) => tab.kind === "file")!;
    if (original.kind !== "file") throw new Error("Expected a File Tab");
    const siblingId = "synthetic-sibling-file-tab";
    const paneId = state.activePaneId;
    // A synthetic ownership fixture exercises the reducer's Session/Tab seam:
    // both File Tabs own independent windows over the same Session evidence.
    state = {
      ...state,
      tabs: { ...state.tabs, [siblingId]: { ...original, id: siblingId } },
      panes: {
        ...state.panes,
        [paneId]: { ...state.panes[paneId]!, tabIds: [...state.panes[paneId]!.tabIds, siblingId] },
      },
    };
    const dispatch = (action: InspectorWorkspaceAction) => { state = inspectorWorkspaceReducer(state, action); };
    const fileTab = (tabId: string) => {
      const tab = state.tabs[tabId]!;
      if (tab.kind !== "file") throw new Error("Expected a File Tab");
      return tab;
    };
    const otherSessionId = "another-session";
    dispatch({
      type: "session/opened", placement: "current",
      session: { overview: { ...source, sessionId: otherSessionId }, openedAt: "2026-10-02T00:01:00Z" },
    });
    const otherTabId = Object.values(state.tabs).find((tab) => tab.kind === "file" && tab.sessionId === otherSessionId)!.id;
    const key = documentRowsKey(PAGE_ID, 0);
    for (const [ownerId, tabId] of [[sessionId, original.id], [sessionId, siblingId], [otherSessionId, otherTabId]]) {
      const request = { sessionId: ownerId!, tabId: tabId!, key, requestId: `rows-${tabId}` };
      dispatch({ type: "document/rows-started", ...request, offset: 0, limit: 50 });
      if (tabId !== siblingId) dispatch({ type: "document/rows-loaded", ...request, data: windowA });
    }
    const otherTabBefore = fileTab(otherTabId);
    const otherSessionBefore = state.sessions[otherSessionId];
    expect(fileTab(original.id).rows[key]?.data).toBe(windowA);
    expect(fileTab(siblingId).rows[key]?.loading).toBe(true);

    dispatch({ type: "document/page-started", sessionId, pageId: PAGE_ID, requestId: "replacement", detail: true });
    dispatch({ type: "document/page-loaded", sessionId, pageId: PAGE_ID, requestId: "replacement", page: page([rowsBlock("B"), rowsBlock("A")]) });
    dispatch({ type: "document/rows-loaded", sessionId, tabId: siblingId, key, requestId: `rows-${siblingId}`, data: windowA });

    expect(fileTab(original.id).rows[key]).toBeUndefined();
    expect(fileTab(siblingId).rows[key]).toBeUndefined();
    expect(fileTab(otherTabId)).toBe(otherTabBefore);
    expect(fileTab(otherTabId).rows[key]?.data).toBe(windowA);
    expect(state.sessions[otherSessionId]).toBe(otherSessionBefore);
  });

  test("preserves same-operation paging, another page's windows and the Preview slot", () => {
    const initial: RowsBlock = {
      ...rowsBlock("A"), operation: { functionId: "csv.preview", request: { scope: "A", options: { left: 1, right: 2 } } },
    };
    const subject = opened([initial]);
    const owner = { sessionId: subject.sessionId, tabId: subject.tabId };
    const key = documentRowsKey(PAGE_ID, 0);
    subject.dispatch({ type: "document/rows-started", ...owner, key, requestId: "first", offset: 0, limit: 50 });
    subject.dispatch({ type: "document/rows-loaded", ...owner, key, requestId: "first", data: windowA });
    subject.dispatch({ type: "document/rows-started", ...owner, key, requestId: "next", offset: 50, limit: 50 });
    const otherKey = documentRowsKey("another-page", 0);
    subject.dispatch({ type: "document/rows-started", ...owner, key: otherKey, requestId: "other", offset: 0, limit: 50 });
    subject.dispatch({ type: "document/rows-loaded", ...owner, key: otherKey, requestId: "other", data: windowA });
    subject.dispatch({
      type: "document/preview-started", ...owner, pageId: PAGE_ID, title: "Preview A", requestId: "preview",
      operation: { functionId: "csv.preview", request: { scope: "A" } }, offset: 0, limit: 50,
    });
    subject.dispatch({ type: "document/preview-loaded", ...owner, requestId: "preview", data: windowA });
    const previous = subject.tab();
    subject.replace([{
      ...initial, title: "Updated title",
      operation: { functionId: "csv.preview", request: { options: { right: 2, left: 1 }, scope: "A" } },
    }]);

    expect(subject.tab().rows).toBe(previous.rows);
    expect(subject.tab().preview).toBe(previous.preview);
    const nextWindow = { ...windowA, offset: 50 };
    subject.dispatch({ type: "document/rows-loaded", ...owner, key, requestId: "next", data: nextWindow });
    expect(subject.tab().rows[key]?.data).toBe(nextWindow);
    expect(subject.tab().rows[otherKey]?.data).toBe(windowA);
  });

  test("remounts custom blocks for a replacement page while retaining their key during ordinary rerenders", () => {
    const a: DocumentBlock = { type: "custom", kind: "csv.probe", payload: { scope: "A" } };
    const b: DocumentBlock = { type: "custom", kind: "csv.probe", payload: { scope: "B" } };
    const source = overview([a, b]);
    const renderKeys = (projected?: DocumentPage) => {
      const view: DocumentSessionView = {
        overview: source, descriptors: {}, outline: {}, rows: {}, preview: null,
        pages: projected ? { [PAGE_ID]: { status: "loaded", page: projected } } : {},
      };
      const keys: string[] = [];
      renderToStaticMarkup(<I18nProvider><DocumentRenderer
        view={view} page={resolveDocumentPage(view, PAGE_ID)!} landing actions={{}} sessionKey="test-session" readCost={null}
        renderers={{ "csv.probe": (input) => { keys.push(input.blockKey); return null; } }}
      /></I18nProvider>);
      return keys;
    };
    const first = renderKeys();
    expect(renderKeys()).toEqual(first);
    const replacement = page([b, a]);
    const replaced = renderKeys(replacement);
    expect(replaced[0]).not.toBe(first[0]);
    expect(replaced[1]).not.toBe(first[1]);
    expect(renderKeys(replacement)).toEqual(replaced);
  });

  test("hands each custom block only its own kind's remembered choices", () => {
    // ADR-0173: one memory for the page, scoped per kind before a renderer
    // sees it, so two kinds never read or overwrite each other's choices.
    const memory = createPresentationMemory({ "csv.probe.order": "byValue", "csv.gauge.order": "byName" });
    const blocks: DocumentBlock[] = [
      { type: "custom", kind: "csv.probe", payload: {} },
      { type: "custom", kind: "csv.gauge", payload: {} },
    ];
    const view: DocumentSessionView = {
      overview: overview(blocks), descriptors: {}, outline: {}, rows: {}, preview: null, pages: {},
    };
    const seen: Record<string, PresentationMemory> = {};
    renderToStaticMarkup(<I18nProvider><DocumentRenderer
      view={view} page={resolveDocumentPage(view, PAGE_ID)!} landing actions={{ memory }} sessionKey="test-session"
      readCost={null}
      renderers={{
        "csv.probe": (input) => { seen.probe = input.memory; return null; },
        "csv.gauge": (input) => { seen.gauge = input.memory; return null; },
      }}
    /></I18nProvider>);
    expect(seen.probe?.read("order")).toBe("byValue");
    expect(seen.gauge?.read("order")).toBe("byName");
    seen.probe?.remember("order", "byName");
    expect(memory.read("csv.probe.order")).toBe("byName");
    expect(memory.read("csv.gauge.order")).toBe("byName");
    seen.gauge?.remember("order", null);
    expect(memory.read("csv.gauge.order")).toBeNull();
    expect(memory.read("csv.probe.order")).toBe("byName");
  });
});
