import { describe, expect, test } from "bun:test";
import { workbenchTabContexts, workbenchTabSourcePath, workbenchTabTitle } from "../src/components/workbench/workbenchTabPresentation";
import { interpolate, type MessageKey } from "../src/i18n";
import { messages as en } from "../src/i18n";
import type { OpeningTabBinding, WorkspaceTabBinding } from "../src/types";
import { generationJob } from "./generationFixtures";
import { elementWith, openingTag, textOf } from "./markupQueries";
import { fileTabBinding, sessionBinding } from "./sessionFixtures";
import { installWindowStub, paneOf, renderWorkbench, twoColumns } from "./workbenchFixtures";

const t = (key: MessageKey, params?: Record<string, string | number>) => interpolate(en[key], params);
const file = (tabId: string, sourcePath: string, sourceName = "orders.parquet") => fileTabBinding(undefined, {
  tabId, sessionId: tabId, sourceName, sourcePath,
});
const contexts = (tabs: readonly WorkspaceTabBinding[]) => Object.fromEntries(workbenchTabContexts(tabs, t));

function opening(tabId: string, sourcePath: string | null): OpeningTabBinding {
  return {
    kind: "opening", tabId, openRequestId: tabId,
    target: {
      sourceName: "orders.parquet", sourcePath, targetKind: "parquetFile", remote: false,
      replay: { kind: "workspaceEntry", rootId: "root-1", entryId: tabId, mode: "focusOrOpen", openToSide: false },
    },
    attempt: null, deadlineSeconds: null, heldPhaseUnits: null,
    cancellable: true, failure: null, hasError: false, closing: false,
  };
}

describe("Pane-local Tab source labels", () => {
  test("adds a parent only when the visible title is shared by different paths", () => {
    const first = file("a", "/warehouse/orders.parquet");
    expect(contexts([first, file("b", "/archive/other.parquet", "other.parquet")])).toEqual({});
    expect(contexts([first, file("b", "/archive/orders.parquet")])).toEqual({ a: "warehouse", b: "archive" });
  });

  test("extends repeated parent suffixes only as far as they distinguish the locations", () => {
    expect(contexts([
      file("a", "/projects/live/warehouse/orders.parquet"),
      file("b", "/projects/archive/warehouse/orders.parquet"),
      file("c", "/projects/incoming/orders.parquet"),
    ])).toEqual({ a: "live/warehouse", b: "archive/warehouse", c: "incoming" });
  });

  test("keeps an absolute root when one parent is a suffix of the other", () => {
    expect(contexts([file("a", "/warehouse/orders.parquet"), file("b", "/projects/warehouse/orders.parquet")]))
      .toEqual({ a: "/warehouse", b: "projects/warehouse" });
    expect(contexts([file("a", "/orders.parquet"), file("b", "/projects/orders.parquet")]))
      .toEqual({ a: "/", b: "projects" });
  });

  test("retains raw S3 bucket, prefix, percent escapes and Unicode in distinguishing suffixes", () => {
    expect(contexts([
      file("a", "s3://live/年度%2F原始/orders.parquet"),
      file("b", "s3://archive/年度%2F原始/orders.parquet"),
    ])).toEqual({ a: "live/年度%2F原始", b: "archive/年度%2F原始" });
    expect(contexts([file("a", "s3://bucket/orders.parquet"), file("b", "/bucket/orders.parquet")]))
      .toEqual({ a: "s3://bucket", b: "/bucket" });
  });

  test("same source across Sessions or Revisions gains no path label or new ordinal", () => {
    const first = file("a", "/warehouse/orders.parquet");
    const repeated = { ...first, tabId: "b", sessionId: "b", duplicateOrdinal: 2 };
    const revised = { ...first, tabId: "c", sessionId: "c", sourceRevision: "revision-new" };
    expect(contexts([first, repeated, revised])).toEqual({});
    expect(repeated.duplicateOrdinal).toBe(2);
    expect(contexts([first, repeated, revised, file("d", "/archive/orders.parquet")]))
      .toEqual({ a: "warehouse", b: "warehouse", c: "warehouse", d: "archive" });
  });

  test("groups by the visible name across target kinds and across File and Opening Tabs", () => {
    expect(contexts([
      file("a", "/warehouse/orders.parquet"),
      { ...file("b", "/archive/orders.parquet"), targetKind: "csvFile" },
      opening("c", "/incoming/orders.parquet"),
      opening("unknown", null),
    ])).toEqual({ a: "warehouse", b: "archive", c: "incoming" });
  });

  test("keeps Run titles and uses their source filename when Run display IDs collide", () => {
    const first: WorkspaceTabBinding = {
      ...file("a", "/warehouse/orders.parquet"), kind: "run", runId: "run-1", route: { root: "run", page: "summary" },
    };
    const second: WorkspaceTabBinding = {
      ...file("b", "/warehouse/customers.parquet", "customers.parquet"), kind: "run", runId: "run · 1", route: { root: "run", page: "summary" },
    };
    expect(workbenchTabTitle(first, t)).toBe(workbenchTabTitle(second, t));
    expect(contexts([first, second])).toEqual({ a: "orders.parquet", b: "customers.parquet" });
    expect(first.runId).toBe("run-1");
    expect(contexts([first, { ...second, runId: "run-2" }])).toEqual({});
  });

  test("retains source contexts for matching ordinal/SQL Run display names", () => {
    const first: WorkspaceTabBinding = {
      ...file("a", "/warehouse/orders.parquet"), kind: "run", runId: "opaque-a",
      displayOrdinal: 3, sql: "SELECT COUNT(*) FROM data", route: { root: "run", page: "summary" },
    };
    const second: WorkspaceTabBinding = {
      ...file("b", "/warehouse/customers.parquet", "customers.parquet"), kind: "run", runId: "opaque-b",
      displayOrdinal: 3, sql: "SELECT\nCOUNT(*) FROM data", route: { root: "run", page: "summary" },
    };
    expect(workbenchTabTitle(first, t)).toBe(workbenchTabTitle(second, t));
    expect(contexts([first, second])).toEqual({ a: "orders.parquet", b: "customers.parquet" });
    expect(contexts([first, { ...second, displayOrdinal: 4 }])).toEqual({});
  });

  test("shows the filename when distinct sources have the same display name and parent", () => {
    expect(contexts([file("a", "/warehouse/a.parquet", "orders"), file("b", "/warehouse/b.parquet", "orders")]))
      .toEqual({ a: "a.parquet", b: "b.parquet" });
  });

  test("uses generation destinations while preserving their chosen directory titles", () => {
    const generated = (tabId: string, parent: string): WorkspaceTabBinding => ({
      kind: "generation", tabId, jobId: tabId, hasError: false, closing: false,
      snapshot: generationJob("completed", { directoryName: "tpch", destinationDisplayPath: `${parent}/tpch` }),
    });
    const first = generated("a", "/warehouse");
    expect(workbenchTabTitle(first, t)).toBe("tpch");
    expect(contexts([first, generated("b", "/archive")])).toEqual({ a: "warehouse", b: "archive" });
    expect(workbenchTabSourcePath(first)).toBe("/warehouse/tpch");
  });

  test("removes context when the other same-name source leaves the Pane", () => {
    const first = file("a", "/warehouse/orders.parquet");
    const second = file("b", "/archive/orders.parquet");
    expect(contexts([first, second])).toEqual({ a: "warehouse", b: "archive" });
    expect(contexts([first])).toEqual({});
    expect(contexts([second])).toEqual({});
  });
});

installWindowStub();

describe("Tab label presentation", () => {
  test("renders distinct names, retained Session ordinals and complete tooltips in one strip", () => {
    const first = file("a", "/warehouse/orders.parquet");
    const second = { ...file("b", "/archive/orders.parquet"), duplicateOrdinal: 2 };
    const pane = paneOf(sessionBinding({ tab: first }));
    pane.tabs = [first, second];
    const html = renderWorkbench([pane]);
    const firstTab = elementWith(html, "data-workspace-tab", "a");
    const secondTab = elementWith(html, "data-workspace-tab", "b");
    expect(textOf(elementWith(firstTab, "role", "tab"))).toBe("orders.parquet warehouse");
    expect(textOf(elementWith(secondTab, "role", "tab"))).toBe("orders.parquet archive #2");
    expect(openingTag(firstTab, "role", "tab")).toContain("/warehouse/orders.parquet");
    expect(openingTag(firstTab, "role", "tab")).toContain(first.sourceRevision);
    expect(openingTag(firstTab, "role", "tab")).toContain('tabindex="0"');
    expect(openingTag(secondTab, "role", "tab")).toContain('tabindex="-1"');
  });

  test("does not let another Pane add context to a lone Tab", () => {
    const first = paneOf(sessionBinding({ tab: file("a", "/warehouse/orders.parquet") }), "left");
    const second = paneOf(sessionBinding({ tab: file("b", "/archive/orders.parquet") }), "right");
    const html = renderWorkbench([first, second], twoColumns("left", "right"));
    expect(textOf(elementWith(elementWith(html, "data-workspace-tab", "a"), "role", "tab"))).toBe("orders.parquet");
    expect(textOf(elementWith(elementWith(html, "data-workspace-tab", "b"), "role", "tab"))).toBe("orders.parquet");
  });

  test("Opening Tab tooltips include the original complete path even before a Session exists", () => {
    const tab = opening("pending", "s3://bucket/warehouse/orders.parquet");
    const html = renderWorkbench([{
      id: "pane-1", tabs: [tab], activeTabId: tab.tabId, activeSession: null, activeGeneration: null,
    }]);
    const rendered = elementWith(html, "data-workspace-tab", tab.tabId);
    expect(openingTag(rendered, "role", "tab")).toContain("s3://bucket/warehouse/orders.parquet");
    expect(openingTag(rendered, "role", "tab")).toContain('aria-busy="true"');
  });
});
