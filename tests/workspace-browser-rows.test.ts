import { describe, expect, test } from "bun:test";
import { flattenStorageBrowser, rootSummaryFacts } from "../src/components/explorer/storageBrowserRows";
import { STORAGE_BROWSER_ROOT, type StorageBrowserDirectory, type StorageBrowserSnapshot } from "../src/workbench/useStorageBrowser";
import { applyBrowserEvent, createBrowserProjection, type BrowserProjection } from "../src/workbench/workspaceBrowserReducer";
import type { BrowserEvent, BrowserViewStatus } from "../src/generated/wire/types";
import { complete, encodedBytes, entry, event, status, statusEvent, withNavigation } from "./workspace-browser-fixtures";

function projectionOf(...events: BrowserEvent[]): BrowserProjection {
  let state = createBrowserProjection({ lease: "lease-1", epoch: 1 });
  for (const item of events) state = applyBrowserEvent(state, item, encodedBytes(item)).state;
  return state;
}

function snapshotOf(projection: BrowserProjection): StorageBrowserSnapshot {
  const root: StorageBrowserDirectory = {
    key: STORAGE_BROWSER_ROOT,
    parentKey: null,
    phase: "observed",
    projection,
    failure: null,
    advancing: false,
    navigationFailure: null,
    updateFailure: null,
  };
  return {
    rootId: "root-1",
    directories: new Map([[STORAGE_BROWSER_ROOT, root]]),
    expanded: new Map(),
    focus: null,
    selection: null,
    notice: null,
    noticeSerial: 0,
    halted: null,
  };
}

function messages(projection: BrowserProjection) {
  return flattenStorageBrowser(snapshotOf(projection)).map((row) => (
    row.kind === "entry" ? row.entry.displayId : row.kind === "note" ? row.fact.message : row.label.message
  ));
}

const paused: BrowserViewStatus["root"] = {
  kind: "paused",
  issue: { code: "credentialUnavailable", recovery: "awaitCredentialAvailability", message: "locked" },
};

describe("the projection's facts", () => {
  test("ordinary paging says only that there is more, with the pause as the row's description", () => {
    const paging = withNavigation(status({
      coverage: { ...status().coverage, traversal: { kind: "partial", reason: "deadline", restartRequired: false } },
    }), { next: "cursor-1" });
    const rows = flattenStorageBrowser(snapshotOf(projectionOf(event("lease-1", 1, 1, complete([entry("a")], paging)))));
    expect(rows.map((row) => row.kind === "entry" ? row.entry.displayId : row.kind)).toEqual(["a", "action"]);
    const more = rows[1];
    if (more.kind !== "action") throw new Error("expected Show more");
    expect(more.label.detail?.message).toBe("storageBrowser.morePaused");
    // A restart is worth stating on its own line.
    const restarting = withNavigation(status({
      coverage: { ...status().coverage, traversal: { kind: "partial", reason: "deadline", restartRequired: true } },
    }), { next: "cursor-1" });
    expect(messages(projectionOf(event("lease-1", 1, 1, complete([entry("a")], restarting)))))
      .toEqual(["a", "storageBrowser.partialRestart", "storageBrowser.showMore"]);
  });

  test("a Root paused for one reason says so once", () => {
    const both = status({
      root: paused,
      freshness: { ...status().freshness, state: { kind: "paused", issue: paused.issue } },
    });
    expect(messages(projectionOf(event("lease-1", 1, 1, complete([entry("a")], both)))))
      .toEqual(["storageBrowser.paused", "a"]);
  });

  test("no navigation is offered before any content, and an inactive Root only offers to connect", () => {
    const waiting = withNavigation(status({
      root: { kind: "notActivated" },
      coverage: { ...status().coverage, traversal: { kind: "notStarted" } },
      freshness: { ...status().freshness, state: { kind: "unobserved" } },
    }), { next: "cursor-0", anchor: "anchor-0" });
    expect(messages(projectionOf(event("lease-1", 1, 1, statusEvent(null, waiting)))))
      .toEqual(["storageBrowser.root.notActivated", "storageBrowser.connect"]);
    expect(rootSummaryFacts(snapshotOf(projectionOf(event("lease-1", 1, 1, statusEvent(null, waiting))))
      .directories.get(STORAGE_BROWSER_ROOT))).toEqual([]);
  });

  test("a fresh, complete listing states nothing below its rows", () => {
    const qualified = status({
      coverage: {
        ...status().coverage,
        traversal: { kind: "completedTraversal", basis: { kind: "qualified", profile: "p", scope: { kind: "queriedDirectory" } } },
      },
    });
    expect(messages(projectionOf(event("lease-1", 1, 1, complete([entry("a"), entry("b")], qualified)))))
      .toEqual(["a", "b"]);
    expect(messages(projectionOf(event("lease-1", 1, 1, complete([], qualified))))).toEqual(["storageBrowser.empty"]);
  });
});
