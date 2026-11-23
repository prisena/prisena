import { describe, expect, test } from "bun:test";
import { en } from "../src/i18n/en";
import { messages as catalog } from "../src/i18n";
import { failureMessageKey } from "../src/i18n/failureCopy";
import {
  browserOpenFailureKey,
  failureFact,
  flattenStorageBrowser,
  ftpsFact,
  pausedFact,
  rootKindLabel,
  rootSummaryFacts,
  sftpFact,
  storageBrowserFileAction,
  storageBrowserOpensFiles,
  storageBrowserProtocol,
  type StorageBrowserTreeRow,
} from "../src/components/explorer/storageBrowserRows";
import { STORAGE_BROWSER_ROOT, type StorageBrowserDirectory, type StorageBrowserSnapshot } from "../src/workbench/useStorageBrowser";
import { applyBrowserEvent, createBrowserProjection, type BrowserProjection } from "../src/workbench/workspaceBrowserReducer";
import type { BrowserCoverageScope, BrowserEvent, BrowserViewStatus, RemoteRootFacts } from "../src/generated/wire/types";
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

function rowLabel(row: StorageBrowserTreeRow) {
  return row.kind === "entry" ? row.entry.displayId : row.kind === "note" ? row.fact.message : row.label.message;
}

function messages(projection: BrowserProjection) {
  return flattenStorageBrowser(snapshotOf(projection)).map(rowLabel);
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
    expect(rootSummaryFacts(projection(sftp), "sftp", { kind: "copy", limitBytes: 4096 }).map((fact) => fact.message)).toEqual([
      "storageBrowser.summary.shown",
      "storageBrowser.summary.serverReported",
      "storageBrowser.summary.sftpPerOperation",
      "storageBrowser.summary.sftpNoIdentity",
      "storageBrowser.summary.sftpNoOpen",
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
      code: "throttled", recovery: "boundedBackoff", message: "throttled",
    } } }).detail?.message).toBe("storageBrowser.recovery.explicitRetry");
  });
});

const lockedRefusal = { kind: "refused", refusal: { kind: "unavailable", issue: {
  code: "credentialUnavailable", recovery: "awaitCredentialAvailability", message: "credentialUnavailable",
} } } as const;

describe("a locked credential vault (WP10b review F4)", () => {
  test("a refused gesture names the unlock, never only a refresh", () => {
    // Refreshing while the vault is locked is refused again; the way on is unlocking.
    const detail = failureFact(lockedRefusal).detail?.message;
    expect(detail).toBe("storageBrowser.recovery.unlockVault");
    expect(catalog[detail ?? "storageBrowser.recovery.explicitRetry"]).toMatch(/unlock/i);
    expect(en["storageBrowser.recovery.unlockVault"]).not.toMatch(/Refresh to try again/);
    // A paused Root or listing says the same, whatever its calibration.
    for (const calibration of ["explicitAndManualOnly", "budgetedWhileActivated"] as const) {
      expect(pausedFact("credentialUnavailable", "awaitCredentialAvailability", undefined, calibration).detail?.message)
        .toBe("storageBrowser.recovery.unlockVault");
    }
  });

  test("a locked Root offers to show Connections once, and only where the Window has them", () => {
    const both = status({
      root: paused,
      freshness: { ...status().freshness, state: { kind: "paused", issue: paused.issue } },
    });
    const snapshot = snapshotOf(projectionOf(event("lease-1", 1, 1, complete([entry("a")], both))));
    const offered = flattenStorageBrowser(snapshot, 1, { canShowConnections: true });
    expect(offered.map(rowLabel)).toEqual(["storageBrowser.paused", "storageBrowser.openConnections", "a"]);
    expect(offered.find((row) => row.kind === "action")).toMatchObject({ action: "openConnections", busy: false, failure: null });
    expect(flattenStorageBrowser(snapshot).map(rowLabel)).toEqual(["storageBrowser.paused", "a"]);
  });

  test("a listing that failed on a locked vault offers Connections beside Retry", () => {
    const failed: StorageBrowserSnapshot = {
      ...snapshotOf(projectionOf()),
      directories: new Map([[STORAGE_BROWSER_ROOT, {
        key: STORAGE_BROWSER_ROOT, parentKey: null, phase: "failed", projection: null, failure: lockedRefusal,
        advancing: false, navigationFailure: null, updateFailure: null,
      }]]),
    };
    const rows = flattenStorageBrowser(failed, 1, { canShowConnections: true });
    expect(rows.map((row) => row.kind === "action" ? row.action : row.kind)).toEqual(["retry", "openConnections"]);
    const retry = rows[0];
    expect(retry.kind === "action" ? retry.failure?.detail?.message : null).toBe("storageBrowser.recovery.unlockVault");
    // Any other failure offers nothing more.
    const unreachable: StorageBrowserSnapshot = {
      ...failed,
      directories: new Map([[STORAGE_BROWSER_ROOT, { ...failed.directories.get(STORAGE_BROWSER_ROOT)!, failure: { kind: "transport" } }]]),
    };
    expect(flattenStorageBrowser(unreachable, 1, { canShowConnections: true }).map((row) => row.kind === "action" ? row.action : row.kind))
      .toEqual(["retry"]);
  });
});

describe("an SFTP Root's own words (WP10b review F2)", () => {
  const issueKey = (fact: ReturnType<typeof pausedFact>) => {
    const reason = fact.params?.reason;
    if (reason?.kind !== "message") throw new Error("missing reason");
    return reason.key;
  };

  test("a first contact or a pending review reads as a host key to review, never a changed identity", () => {
    // Native reports both a first contact and an unresolved observation as
    // trustChanged (sftp_source.rs acquisition_failure); the Connections view
    // tells them apart, the Explorer must not guess.
    const fact = sftpFact(pausedFact("trustChanged", "awaitTrustRepair", undefined, "budgetedWhileActivated"));
    expect(issueKey(fact)).toBe("storageBrowser.issue.sftpHostKeyReview");
    expect(catalog[issueKey(fact)]).not.toMatch(/changed/);
    expect(fact.detail?.message).toBe("storageBrowser.recovery.sftpHostKeyReview");
    // On an SFTP Root's rows, the Root's own pause carries the same words.
    const reviewing = status({
      root: { kind: "paused", issue: { code: "trustChanged", recovery: "awaitTrustRepair", message: "TrustChanged" } },
    });
    const [rootFact] = flattenStorageBrowser(
      snapshotOf(projectionOf(event("lease-1", 1, 1, complete([entry("a")], reviewing)))), 1, { protocol: "sftp" },
    );
    expect(rootFact.kind === "note" ? issueKey(rootFact.fact) : null).toBe("storageBrowser.issue.sftpHostKeyReview");
    // Another protocol (HDFS, FTP) keeps the generic words.
    expect(issueKey(pausedFact("trustChanged", "awaitTrustRepair"))).toBe("storageBrowser.issue.trustChanged");
  });

  test("a limit names the per-Connection connection-attempt budget, a refused gesture's included", () => {
    expect(sftpFact(pausedFact("limit", "awaitCapacityOrScopeChange", undefined, "budgetedWhileActivated")).detail?.message)
      .toBe("storageBrowser.recovery.sftpAttempts");
    // A gesture the budget refused: the generic recovery would only say to refresh.
    expect(sftpFact(failureFact({ kind: "refused", refusal: { kind: "unavailable", issue: {
      code: "limit", recovery: "awaitCapacityOrScopeChange", message: "Limit",
    } } })).detail?.message).toBe("storageBrowser.recovery.sftpAttempts");
    expect(en["storageBrowser.recovery.sftpAttempts"]).toMatch(/4 connection attempts per minute/);
    expect(en["storageBrowser.recovery.sftpAttempts"]).not.toMatch(/sign-in budget/);
  });

  test("an unknown cause says SFTP v3 may not tell a missing path from a permission problem", () => {
    const fact = sftpFact(pausedFact("unknownCause", "budgetedPermissionRecheck", undefined, "budgetedWhileActivated"));
    expect(issueKey(fact)).toBe("storageBrowser.issue.sftpServerStatus");
    expect(en["storageBrowser.issue.sftpServerStatus"]).toMatch(/SFTP v3/);
    expect(en["storageBrowser.issue.sftpServerStatus"]).toMatch(/permission/);
  });

  test("a failed listing's retry row speaks SFTP inside its failure", () => {
    const trust = { kind: "refused", refusal: { kind: "unavailable", issue: {
      code: "trustChanged", recovery: "awaitTrustRepair", message: "TrustChanged",
    } } } as const;
    const failed: StorageBrowserSnapshot = {
      ...snapshotOf(projectionOf()),
      directories: new Map([[STORAGE_BROWSER_ROOT, {
        key: STORAGE_BROWSER_ROOT, parentKey: null, phase: "failed", projection: null, failure: trust,
        advancing: false, navigationFailure: null, updateFailure: null,
      }]]),
    };
    const [retry] = flattenStorageBrowser(failed, 1, { protocol: "sftp" });
    expect(retry.kind === "action" && retry.failure ? issueKey(retry.failure) : null).toBe("storageBrowser.issue.sftpHostKeyReview");
  });
});

describe("an FTPS Root's own words (WP11b)", () => {
  const reasonKey = (fact: ReturnType<typeof pausedFact>) => {
    const reason = fact.params?.reason;
    if (reason?.kind !== "message") throw new Error("missing reason");
    return reason.key;
  };
  const rowsOf = (state: BrowserViewStatus, canShowConnections = false) =>
    flattenStorageBrowser(snapshotOf(projectionOf(event("lease-1", 1, 1, complete([entry("a")], state)))), 1,
      { protocol: "ftps", canShowConnections });

  test("a first contact or a pending review reads as a certificate to review, never a changed identity", () => {
    // Native reports a first contact, an unresolved observation, an unproven
    // key and an unusable certificate alike as trustChanged (WP11b review
    // P2-1): the words hold for all four.
    const fact = ftpsFact(pausedFact("trustChanged", "awaitTrustRepair", undefined, "budgetedWhileActivated"));
    expect(reasonKey(fact)).toBe("storageBrowser.issue.ftpsCertificateReview");
    expect(catalog[reasonKey(fact)]).not.toMatch(/changed/);
    expect(catalog[reasonKey(fact)]).toMatch(/could not be verified; review it in Connections/);
    expect(fact.detail?.message).toBe("storageBrowser.recovery.ftpsCertificateReview");
    const reviewing = status({
      root: { kind: "paused", issue: { code: "trustChanged", recovery: "awaitTrustRepair", message: "TrustChanged" } },
    });
    const [rootFact] = rowsOf(reviewing);
    expect(rootFact.kind === "note" ? reasonKey(rootFact.fact) : null).toBe("storageBrowser.issue.ftpsCertificateReview");
    // An SFTP Root keeps its own host-key words.
    const [sftpRoot] = flattenStorageBrowser(
      snapshotOf(projectionOf(event("lease-1", 1, 1, complete([entry("a")], reviewing)))), 1, { protocol: "sftp" },
    );
    expect(sftpRoot.kind === "note" ? reasonKey(sftpRoot.fact) : null).toBe("storageBrowser.issue.sftpHostKeyReview");
  });

  test("an unknown cause names 550's ambiguity among its causes, and a limit names the connection-attempt budget", () => {
    const unknown = ftpsFact(pausedFact("unknownCause", "budgetedPermissionRecheck", undefined, "budgetedWhileActivated"));
    expect(reasonKey(unknown)).toBe("storageBrowser.issue.ftpsServerStatus");
    expect(catalog["storageBrowser.issue.ftpsServerStatus"]).toMatch(/550/);
    expect(catalog["storageBrowser.issue.ftpsServerStatus"]).toMatch(/the cause is not known/);
    expect(ftpsFact(pausedFact("limit", "awaitCapacityOrScopeChange", undefined, "budgetedWhileActivated")).detail?.message)
      .toBe("storageBrowser.recovery.ftpsAttempts");
    expect(ftpsFact(failureFact({ kind: "refused", refusal: { kind: "unavailable", issue: {
      code: "limit", recovery: "awaitCapacityOrScopeChange", message: "Limit",
    } } })).detail?.message).toBe("storageBrowser.recovery.ftpsAttempts");
    expect(catalog["storageBrowser.recovery.ftpsAttempts"]).toMatch(/4 connection attempts per minute/);
  });

  test("both v1 NotQualified reasons have FTPS words, paused or standing", () => {
    for (const [reason, phrase] of [
      ["machineListingUnavailable", "storageBrowser.issue.ftpsNoMachineListing"],
      ["tlsListingNotQualified", "storageBrowser.issue.ftpsTlsRefused"],
    ] as const) {
      expect(reasonKey(ftpsFact(pausedFact("unsupportedPath", "terminal", reason)))).toBe(phrase);
      const standing = status({ navigation: { ...status().navigation, qualification: {
        ...status().navigation.qualification, reason,
      } } });
      const note = rowsOf(standing).find((row) => row.kind === "note" && row.fact.message === "storageBrowser.issue.ftpsNotQualified");
      expect(note?.kind === "note" ? reasonKey(note.fact) : null).toBe(phrase);
    }
    expect(catalog["storageBrowser.issue.ftpsNoMachineListing"]).toMatch(/MLSD/);
    expect(catalog["storageBrowser.issue.ftpsNoMachineListing"]).toMatch(/never parses LIST/);
    expect(catalog["storageBrowser.issue.ftpsTlsRefused"]).toMatch(/AUTH TLS/);
    expect(catalog["storageBrowser.issue.ftpsTlsRefused"]).toMatch(/PBSZ\/PROT P/);
    expect(catalog["storageBrowser.issue.ftpsTlsRefused"]).toMatch(/a data connection presented another certificate/);
    // Another source keeps the generic qualification sentences.
    expect(pausedFact("unsupportedPath", "terminal", "tlsListingNotQualified").params?.reason)
      .toEqual({ kind: "message", key: "storageBrowser.qualification.tlsListingNotQualified" });
  });

  test("a server truncation notice, an omitted name and a normal end each read as what happened (F2)", () => {
    // The core ends a server notice as Partial{serverTruncation} and a client
    // omission as Partial{unrepresentableEntries} (never completed).
    const truncated = status({ coverage: { ...status().coverage, traversal: {
      kind: "partial", reason: "serverTruncation", restartRequired: true,
    } } });
    expect(rowsOf(truncated).some((row) => row.kind === "note" && row.fact.message === "storageBrowser.issue.ftpsServerTruncated"))
      .toBe(true);
    const omitted = status({ coverage: { ...status().coverage, unrepresentableEntries: 1, traversal: {
      kind: "partial", reason: "unrepresentableEntries", restartRequired: true,
    } } });
    const notes = rowsOf(omitted).filter((row) => row.kind === "note").map((row) => row.kind === "note" ? row.fact.message : null);
    expect(notes).toContain("storageBrowser.issue.ftpsNamesOmitted");
    expect(notes).toContain("storageBrowser.unrepresentable");
    expect(notes).not.toContain("storageBrowser.issue.ftpsServerTruncated");
    const projection = (state: BrowserViewStatus) => snapshotOf(projectionOf(event("lease-1", 1, 1, complete([entry("a")], state))))
      .directories.get(STORAGE_BROWSER_ROOT);
    const fresh = status({ freshness: { ...status().freshness, leaseAcquisition: "freshPerOperation", calibrationMode: "budgetedWhileActivated" } });
    expect(rootSummaryFacts(projection(fresh), "ftps", { kind: "copy", limitBytes: 4096 }).map((fact) => fact.message)).toEqual([
      "storageBrowser.summary.shown",
      "storageBrowser.summary.ftpsServerReported",
      "storageBrowser.summary.ftpsPerOperation",
      "storageBrowser.summary.ftpsNoIdentity",
      "storageBrowser.summary.ftpsNoOpen",
    ]);
    // A Partial ending claims no completeness in the summary at all.
    expect(rootSummaryFacts(projection({ ...fresh, coverage: truncated.coverage }), "ftps").map((fact) => fact.message))
      .not.toContain("storageBrowser.summary.ftpsServerReported");
    expect(catalog["storageBrowser.summary.ftpsServerReported"]).toMatch(/mirrors what the server last reported/);
    expect(catalog["storageBrowser.summary.ftpsPerOperation"]).toMatch(/TLS connection/);
    // An SFTP Root keeps its own summary.
    expect(rootSummaryFacts(projection(fresh), "sftp").map((fact) => fact.message)).toContain("storageBrowser.summary.sftpPerOperation");
  });

  test("a locked vault on an FTPS Root offers to show Connections", () => {
    const locked = status({ root: paused });
    const actions = rowsOf(locked, true).filter((row) => row.kind === "action").map((row) => row.kind === "action" ? row.action : null);
    expect(actions).toContain("openConnections");
  });
});

describe("protocol and Open are read from the transport (WP10b review)", () => {
  const remote = (transport: RemoteRootFacts["transport"]): RemoteRootFacts => ({
    mountId: "mount-1", connectionId: "connection-1", connectionName: "Archive", connectionRevision: "revision-1", transport,
    fileOpen: { kind: transport === "sshPinnedHostKey" || transport === "ftpsPinnedCertificate" ? "none" : "direct" },
  });

  test("an SFTP Root is the pinned SSH host-key transport, whatever its kind", () => {
    expect(storageBrowserProtocol({ remote: remote("sshPinnedHostKey") })).toBe("sftp");
    expect(rootKindLabel({ remote: remote("sshPinnedHostKey") })).toBe("explorer.sftp");
    // Another protocol may share remoteDirectory (WP11b's FTP): it is not SFTP.
    expect(storageBrowserProtocol({ remote: remote("httpsSystemTrust") })).toBeUndefined();
    expect(storageBrowserProtocol({ remote: remote("ftpsPinnedCertificate") })).toBe("ftps");
    expect(rootKindLabel({ remote: remote("ftpsPinnedCertificate") })).toBe("explorer.ftps");
    expect(rootKindLabel({ remote: remote("httpsSystemTrust") })).toBe("explorer.remote");
    expect(rootKindLabel({ remote: undefined })).toBe("explorer.local");
  });

  test("SFTP/FTPS none profiles offer no Open, while copy summaries disclose a limit", () => {
    expect(storageBrowserOpensFiles({ remote: remote("sshPinnedHostKey") })).toBe(false);
    expect(storageBrowserOpensFiles({ remote: remote("ftpsPinnedCertificate") })).toBe(false);
    expect(storageBrowserOpensFiles({ remote: remote("httpsSystemTrust") })).toBe(true);
    expect(storageBrowserOpensFiles({ remote: undefined })).toBe(true);
    expect(en["storageBrowser.summary.sftpNoOpen"]).toContain("temporary copy on this Mac (up to {limit})");
  });

  test("a metadata-only Kerberos root has HDFS browsing without a file action", () => {
    const root = { remote: { ...remote("hdfsKerberos"), fileOpen: { kind: "none" } } } as const;
    expect(storageBrowserProtocol(root)).toBe("hdfs");
    expect(rootKindLabel(root)).toBe("storageBrowser.hdfs.rootKind");
    expect(storageBrowserOpensFiles(root)).toBe(false);
    expect(storageBrowserFileAction(root, entry("file-1", "example.parquet"))).toBeNull();
  });

  test("a protected Kerberos root offers its native direct Open", () => {
    const root = { remote: remote("hdfsKerberos") };
    expect(storageBrowserProtocol(root)).toBe("hdfs");
    expect(storageBrowserOpensFiles(root)).toBe(true);
    expect(storageBrowserOpensFiles({
      remote: { ...root.remote, fileOpen: { kind: "copy", limitBytes: 100 } },
    })).toBe(false);
  });

  test("unsupported HDFS file layouts keep their specific Open and live-read reasons", () => {
    const root = { remote: remote("hdfsKerberos") };
    const cases = [
      ["hdfsErasureCoded", "storageBrowserErasureCoded", "erasure-coded", "failure.shared.hdfsErasureCoded"],
      ["hdfsEncryptionZone", "storageBrowserEncryptionZone", "encryption-zone", "failure.shared.hdfsEncryptionZone"],
    ] as const;
    for (const [kind, openCode, subject, message] of cases) {
      expect(storageBrowserFileAction(root, { ...entry("file-1", "oracle.parquet"), kind })).toBeNull();
      expect(browserOpenFailureKey(openCode)).toBe(message);
      expect(failureMessageKey("unsupportedSource", "parquet", subject)).toBe(message);
    }
  });

  test("a refused Open reads as words, never as its native code", () => {
    expect(browserOpenFailureKey("storageBrowserOpenUnavailable")).toBe("storageBrowser.openUnavailable");
    expect(en["storageBrowser.openUnavailable"]).toMatch(/not available yet/);
    expect(en["storageBrowser.openUnavailable"]).not.toMatch(/Refresh/);
    expect(browserOpenFailureKey("storageBrowserCapacityUnavailable")).toBe("storageBrowser.openCapacity");
    expect(browserOpenFailureKey("storageBrowserRevoked")).toBe("storageBrowser.openRevoked");
    const protection = browserOpenFailureKey("sourceProtectionInsufficient");
    expect(protection).toBe("operationFailure.sourceProtectionInsufficient");
    expect(catalog[protection]).toBe("The source protection did not meet the requirements for this read.");
    expect(browserOpenFailureKey("storageBrowserEntryChanged")).toBe("storageBrowser.openFailed");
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
