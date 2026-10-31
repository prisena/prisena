import { describe, expect, test } from "bun:test";
import { en } from "../src/i18n/en";
import { failureFact, flattenStorageBrowser, rootSummaryFacts, pausedFact } from "../src/components/explorer/storageBrowserRows";
import { STORAGE_BROWSER_ROOT, type StorageBrowserDirectory, type StorageBrowserSnapshot } from "../src/workbench/useStorageBrowser";
import { applyBrowserEvent, createBrowserProjection, type BrowserProjection } from "../src/workbench/workspaceBrowserReducer";
import type { BrowserCoverageScope, BrowserEvent, BrowserViewStatus } from "../src/generated/wire/types";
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

/** A completed traversal with no rows, on the given basis and omission counts. */
function nothingListed(
  basis: Extract<BrowserViewStatus["coverage"]["traversal"], { kind: "completedTraversal" }>["basis"],
  omissions: Partial<Pick<BrowserViewStatus["coverage"], "unrepresentableEntries" | "clientSkippedEntries" | "serverSkippedEntries">> = {},
) {
  return messages(projectionOf(event("lease-1", 1, 1, complete([], status({
    coverage: { ...status().coverage, traversal: { kind: "completedTraversal", basis }, ...omissions },
  })))));
}

describe("an empty listing needs evidence (P1-4)", () => {
  const folder = { kind: "queriedDirectory" } as const;

  test("only a qualified traversal of the whole folder with nothing omitted calls it empty", () => {
    expect(nothingListed({ kind: "qualified", profile: "p", scope: folder })).toEqual(["storageBrowser.empty"]);
    for (const omissions of [{ unrepresentableEntries: 1 }, { clientSkippedEntries: 2 }, { serverSkippedEntries: 3 }]) {
      expect(nothingListed({ kind: "qualified", profile: "p", scope: folder }, omissions)).not.toContain("storageBrowser.empty");
    }
    // A narrower qualified scope proves nothing about the folder.
    expect(nothingListed({ kind: "qualified", profile: "p", scope: { kind: "retainedWindow" } }))
      .toEqual(["storageBrowser.noneListed"]);
  });

  test("a clean server report says only what the server reported", () => {
    expect(nothingListed({ kind: "serverReported" })).toEqual(["storageBrowser.serverReportedEmpty"]);
    expect(nothingListed({ kind: "serverReported" }, { serverSkippedEntries: 2 }))
      .toEqual(["storageBrowser.serverSkipped"]);
  });

  test("known truncation and unknown completeness draw no empty-folder conclusion", () => {
    expect(nothingListed({ kind: "knownTruncated" })).toEqual(["storageBrowser.serverTruncated"]);
    expect(nothingListed({ kind: "unknown" })).toEqual(["storageBrowser.noneListed"]);
    expect(nothingListed({ kind: "unknown" }, { unrepresentableEntries: 1 })).toEqual(["storageBrowser.unrepresentable"]);
  });
});

describe("the Root summary", () => {
  function summary(state: BrowserViewStatus) {
    const projection = projectionOf(event("lease-1", 1, 1, complete([entry("a")], state)));
    return rootSummaryFacts(snapshotOf(projection).directories.get(STORAGE_BROWSER_ROOT)).map((fact) => fact.message);
  }

  test("says complete only for what a qualified basis covers (P2-5)", () => {
    const qualified = (scope: BrowserCoverageScope) => status({
      coverage: { ...status().coverage, traversal: { kind: "completedTraversal", basis: { kind: "qualified", profile: "p", scope } } },
    });
    expect(summary(qualified({ kind: "queriedDirectory" }))).toContain("storageBrowser.summary.complete");
    expect(summary(qualified({ kind: "keyRange", comparator: "utf8UnsignedBytes" })))
      .toEqual(["storageBrowser.summary.shown", "storageBrowser.summary.completeRange"]);
    expect(summary(qualified({ kind: "retainedWindow" })))
      .toEqual(["storageBrowser.summary.shown", "storageBrowser.summary.completeShown"]);
  });

  test("discloses manual-only calibration and mount-time credentials while they hold (P2-6)", () => {
    const transitional = status({
      freshness: { ...status().freshness, calibrationMode: "explicitAndManualOnly", leaseAcquisition: "mountedRootGeneration" },
    });
    expect(summary(transitional)).toEqual([
      "storageBrowser.summary.shown",
      "storageBrowser.summary.serverReported",
      "storageBrowser.summary.manualRefresh",
      "storageBrowser.summary.mountedCredentials",
    ]);
    expect(summary(status())).toEqual(["storageBrowser.summary.shown", "storageBrowser.summary.serverReported"]);
  });

  test("an SFTP Root discloses per-operation sign-in and the absence of object identity (WP10b)", () => {
    const projection = (state: BrowserViewStatus) => snapshotOf(projectionOf(event("lease-1", 1, 1, complete([entry("a")], state))))
      .directories.get(STORAGE_BROWSER_ROOT);
    const sftp = status({ freshness: { ...status().freshness, leaseAcquisition: "freshPerOperation", calibrationMode: "budgetedWhileActivated" } });
    expect(rootSummaryFacts(projection(sftp), "sftp").map((fact) => fact.message)).toEqual([
      "storageBrowser.summary.shown",
      "storageBrowser.summary.serverReported",
      "storageBrowser.summary.sftpPerOperation",
      "storageBrowser.summary.sftpNoIdentity",
    ]);
    // Another source with the same freshness says nothing about SFTP.
    expect(rootSummaryFacts(projection(sftp)).map((fact) => fact.message))
      .toEqual(["storageBrowser.summary.shown", "storageBrowser.summary.serverReported"]);
  });

  test("manual calibration and refused commands do not promise automatic retries", () => {
    expect(pausedFact("endpointUnavailable", "boundedBackoff", undefined, "explicitAndManualOnly").detail?.message)
      .toBe("storageBrowser.recovery.explicitRetry");
    expect(pausedFact("endpointUnavailable", "boundedBackoff", undefined, "budgetedWhileActivated").detail?.message)
      .toBe("storageBrowser.recovery.boundedBackoff");
    expect(failureFact({ kind: "refused", refusal: { kind: "unavailable", issue: {
      code: "credentialUnavailable", recovery: "awaitCredentialAvailability", message: "credentialUnavailable",
    } } }).detail?.message).toBe("storageBrowser.recovery.explicitRetry");
  });
});

describe("selection over a large unordered window (P2-4)", () => {
  test("a resident range is computed once per listing, not once per row", () => {
    const rows = 20_000;
    const order = Array.from({ length: rows }, (_, index) => `r${index}`);
    const unordered = withNavigation(status(), { comparator: "noGlobalOrder", relocation: "retainedOnly" });
    // A projection carrying the whole window, as a segmented snapshot would commit it.
    const base = projectionOf(event("lease-1", 1, 1, complete([], unordered)));
    const view = {
      version: { epoch: 1, sequence: 1 },
      order,
      entries: new Map(order.map((id) => [id, entry(id)])),
    };
    const snapshot = snapshotOf({ ...base, view });
    const selected: StorageBrowserSnapshot = {
      ...snapshot,
      selection: { directoryKey: STORAGE_BROWSER_ROOT, explicit: new Set(), anchor: "r10", range: { kind: "residentRows", anchor: "r10", focus: "r19990" } },
    };
    const started = performance.now();
    const flattened = flattenStorageBrowser(selected);
    const elapsed = performance.now() - started;
    expect(flattened.filter((row) => row.kind === "entry" && row.selected)).toHaveLength(19_981);
    // Quadratic membership took seconds at this size; linear takes milliseconds.
    expect(elapsed).toBeLessThan(1_500);
  });
});

describe("earlier windows", () => {
  test("an anchor offers the earlier window whatever its relocation", () => {
    for (const relocation of ["retainedOnly", "sourceKeySeek", "indexedWindow", "restartTraversal", "unavailable"] as const) {
      const anchored = withNavigation(status(), { relocation, anchor: "earlier-1" });
      const rows = flattenStorageBrowser(snapshotOf(projectionOf(event("lease-1", 1, 1, complete([entry("a")], anchored)))));
      const earlier = rows.find((row) => row.kind === "action" && row.action === "showEarlier");
      expect(earlier?.kind === "action" ? earlier.label.message : null).toBe(
        relocation === "restartTraversal" ? "storageBrowser.showEarlierRestart" : "storageBrowser.showEarlier",
      );
      expect(rows.some((row) => row.key.includes("earlierGone"))).toBe(false);
    }
  });

  test("an evicted anchor reads as not kept only when the source cannot seek back", () => {
    const evicted = (relocation: "retainedOnly" | "unavailable" | "sourceKeySeek") =>
      failureFact({ kind: "refused", refusal: { kind: "anchorEvicted", relocation } });
    expect(evicted("retainedOnly")).toEqual({ tone: "info", message: "storageBrowser.earlierNotKept" });
    expect(evicted("unavailable")).toEqual({ tone: "info", message: "storageBrowser.earlierNotKept" });
    expect(evicted("sourceKeySeek")).toEqual({ tone: "error", message: "storageBrowser.failure.listingChanged" });
  });
});

test("CR-1 qualification causes select catalog copy without provider details", () => {
  const reasons = ["machineListingUnavailable", "directoryBucketNotQualified", "rsaHostKeyNotQualified", "compatibleEndpointConsistencyUnknown", "tlsListingNotQualified", "localNetworkVolumePolling", "localWatchUnavailablePolling"] as const;
  for (const reason of reasons) {
    const fact = pausedFact("unsupportedPath", "terminal", reason);
    expect(fact.params?.reason).toEqual({ kind: "message", key: `storageBrowser.qualification.${reason}` });
    expect(failureFact({ kind: "refused", refusal: { kind: "unavailable", issue: {
      code: "unsupportedPath", recovery: "terminal", message: "untrusted protocol detail", qualificationReason: reason,
    } } })).toEqual(fact);
  }
});


test("CR-3 polling explanations remain visible on observed snapshots and Status", () => {
  const copy = {
    localNetworkVolumePolling: "Network volume: checking for changes periodically. Live updates are unavailable.",
    localWatchUnavailablePolling: "Live updates are unavailable. Checking for changes periodically.",
  } as const;
  for (const reason of ["localNetworkVolumePolling", "localWatchUnavailablePolling"] as const) {
    const key = `storageBrowser.qualification.${reason}` as const;
    const base = status();
    const polling = withNavigation(base, { qualification: {
      ...base.navigation.qualification, server: "unknown", reason,
    } });
    let projection = projectionOf(event("lease-1", 1, 1, complete([entry("a")], polling)));
    expect(messages(projection)).toContain(key);
    const update = event("lease-1", 1, 2, statusEvent({ epoch: 1, sequence: 1 }, polling));
    projection = applyBrowserEvent(projection, update, encodedBytes(update)).state;
    expect(messages(projection)).toContain(key);
    expect(en[key]).toBe(copy[reason]);
    expect(en[key]).not.toMatch(/FSEvents|event.?id|handle|\/private\//i);
  }
});
