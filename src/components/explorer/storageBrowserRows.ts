/**
 * The Storage Browser Explorer's rows and the facts it states, computed from
 * a controller snapshot (`useStorageBrowser`). Pure: no React, no strings.
 *
 * The complete design's §14 limits ordinary UI to necessary facts: how much
 * is shown, whether more can be fetched, the last calibration's scope and
 * time, and catching up or why it paused. Coverage limits (§6), a completed
 * traversal that is only what a server reported, and rows the source could
 * not represent are stated as such; tokens, cursors, anchors, sequences and
 * watermarks never are. `RemovedFromView` reasons explain why something the
 * reader used went away and never claim a physical deletion (§7).
 *
 * Each fact names its catalog key and raw parameters; the component formats
 * counts and times through the i18n formatters and translates nested reasons.
 */
import type {
  BrowserCalibrationMode,
  BrowserCoverage,
  BrowserDisplayId,
  BrowserEntry,
  BrowserErrorCode,
  BrowserLimitReason,
  BrowserRecovery,
  BrowserQualificationReason,
  BrowserRemovalReason,
  BrowserViewStatus,
} from "../../generated/wire/types";
import type { MessageKey } from "../../i18n";
import {
  childDirectoryKey,
  STORAGE_BROWSER_ROOT,
  type StorageBrowserDirectory,
  type StorageBrowserDirectoryKey,
  type StorageBrowserFailure,
  type StorageBrowserNotice,
  type StorageBrowserSelection,
  type StorageBrowserSnapshot,
} from "../../workbench/useStorageBrowser";
import { rangeCovers, windowPositions } from "../../workbench/storageBrowserRanges";
import { projectionRows, projectionStaleness } from "../../workbench/workspaceBrowserReducer";

export const STORAGE_BROWSER_ROW_HEIGHT = 22;
export const STORAGE_BROWSER_ERROR_ROW_HEIGHT = 52;

/** One parameter of a fact, formatted or translated where it is shown. */
export type StorageBrowserFactParam =
  | { readonly kind: "count"; readonly value: number }
  | { readonly kind: "time"; readonly unixMs: number }
  | { readonly kind: "text"; readonly value: string }
  | { readonly kind: "message"; readonly key: MessageKey };

export interface StorageBrowserFact {
  readonly tone: "info" | "warning" | "error";
  readonly message: MessageKey;
  readonly params?: Readonly<Record<string, StorageBrowserFactParam>>;
  /** A longer explanation, offered as the row's description. */
  readonly detail?: StorageBrowserFact;
}

export type StorageBrowserAction = "showMore" | "showEarlier" | "retry" | "reconnect";

export type StorageBrowserTreeRow =
  | {
      readonly kind: "entry";
      readonly key: string;
      readonly directoryKey: StorageBrowserDirectoryKey;
      readonly entry: BrowserEntry;
      readonly depth: number;
      readonly height: number;
      readonly posInSet: number;
      readonly setSize: number;
      /** The row's own listing key, when it is a directory that can be opened. */
      readonly childKey: StorageBrowserDirectoryKey | null;
      /** A directory whose binding native has not resolved: shown, not navigable. */
      readonly unresolvedDirectory: boolean;
      readonly expanded: boolean;
      readonly selected: boolean;
    }
  | {
      readonly kind: "note";
      readonly key: string;
      readonly directoryKey: StorageBrowserDirectoryKey;
      readonly depth: number;
      readonly height: number;
      readonly fact: StorageBrowserFact;
      /** Busy work in progress (`role=status`) is announced but not a stop for focus. */
      readonly progress: boolean;
    }
  | {
      readonly kind: "action";
      readonly key: string;
      readonly directoryKey: StorageBrowserDirectoryKey;
      readonly depth: number;
      readonly height: number;
      readonly action: StorageBrowserAction;
      readonly label: StorageBrowserFact;
      /** What failed, for a retry row; its row is taller to say it. */
      readonly failure: StorageBrowserFact | null;
      readonly busy: boolean;
    };

/** Every row of the projection under the Root, Root's direct children at `depth`. */
export function flattenStorageBrowser(snapshot: StorageBrowserSnapshot, depth = 1): StorageBrowserTreeRow[] {
  const rows: StorageBrowserTreeRow[] = [];
  const visit = (directoryKey: StorageBrowserDirectoryKey, rowDepth: number) => {
    const directory = snapshot.directories.get(directoryKey);
    if (!directory) {
      rows.push(note(directoryKey, rowDepth, "loading", { tone: "info", message: "storageBrowser.loading" }, true));
      return;
    }
    if (directory.phase === "failed" && !directory.projection?.view) {
      rows.push(retryRow(directoryKey, rowDepth, directory.failure));
      return;
    }
    if (!directory.projection) {
      rows.push(note(directoryKey, rowDepth, "loading", { tone: "info", message: "storageBrowser.loading" }, true));
      return;
    }
    const projection = directory.projection;
    const status = projection.status;
    // A cursor or an anchor only means something beside content it belongs to.
    const navigation = projection.view && directory.phase !== "failed" ? status?.navigation : undefined;
    const isRoot = directoryKey === STORAGE_BROWSER_ROOT;
    if (isRoot && status) for (const fact of rootStateFacts(status)) rows.push(fact.row(directoryKey, rowDepth));
    // An anchor names an earlier window reachable now (still resident, or
    // re-fetchable); `relocation` only says how an evicted anchor could be
    // found again, which a refused AtAnchor reports (see failureFact).
    if (navigation?.anchor) {
      rows.push({
        kind: "action",
        key: `action:${directoryKey}:showEarlier`,
        directoryKey,
        depth: rowDepth,
        height: STORAGE_BROWSER_ROW_HEIGHT,
        action: "showEarlier",
        label: { tone: "info", message: navigation.relocation === "restartTraversal"
          ? "storageBrowser.showEarlierRestart" : "storageBrowser.showEarlier" },
        failure: null,
        busy: directory.advancing,
      });
    }
    const entries = projectionRows(projection);
    const selection = snapshot.selection?.directoryKey === directoryKey ? snapshot.selection : null;
    // Positions once per listing: a resident range is then linear, not quadratic.
    const positions = selection?.range?.kind === "residentRows"
      ? windowPositions(projection.view?.order ?? [])
      : NO_POSITIONS;
    entries.forEach((entry, position) => {
      const directoryLike = entry.kind === "directory" || entry.kind === "prefix";
      const navigable = directoryLike && entry.directoryBindingEpoch !== undefined;
      const childKey = navigable ? childDirectoryKey(directoryKey, entry.displayId) : null;
      const expanded = childKey !== null && snapshot.expanded.has(childKey);
      rows.push({
        kind: "entry",
        key: entryRowKey(directoryKey, entry.displayId),
        directoryKey,
        entry,
        depth: rowDepth,
        height: STORAGE_BROWSER_ROW_HEIGHT,
        posInSet: position + 1,
        setSize: entries.length,
        childKey,
        unresolvedDirectory: directoryLike && !navigable,
        expanded,
        selected: selection !== null && selectionCovers(selection, entry, positions),
      });
      if (expanded && childKey !== null) visit(childKey, rowDepth + 1);
    });
    if (directory.phase === "failed") {
      rows.push(retryRow(directoryKey, rowDepth, directory.failure));
      return;
    }
    for (const fact of directoryFacts(directory, entries.length, isRoot)) {
      rows.push(note(directoryKey, rowDepth, fact.id, fact.fact, fact.progress));
    }
    if (directory.navigationFailure) {
      rows.push(note(directoryKey, rowDepth, "navigationFailed", {
        tone: "error",
        message: "storageBrowser.moreFailed",
        detail: failureFact(directory.navigationFailure),
      }, false));
    }
    if (navigation?.next) {
      const traversal = status?.coverage.traversal;
      rows.push({
        kind: "action",
        key: `action:${directoryKey}:showMore`,
        directoryKey,
        depth: rowDepth,
        height: STORAGE_BROWSER_ROW_HEIGHT,
        action: "showMore",
        label: {
          tone: "info",
          message: "storageBrowser.showMore",
          params: { count: count(entries.length) },
          ...(traversal?.kind === "partial"
            ? { detail: { tone: "info", message: "storageBrowser.morePaused", params: { reason: limit(traversal.reason) } } }
            : {}),
        },
        failure: null,
        busy: directory.advancing,
      });
    }
  };
  visit(STORAGE_BROWSER_ROOT, depth);
  return rows;
}

export function entryRowKey(directoryKey: StorageBrowserDirectoryKey, displayId: string) {
  return `entry:${directoryKey}:${displayId}`;
}

function note(
  directoryKey: StorageBrowserDirectoryKey,
  depth: number,
  id: string,
  fact: StorageBrowserFact,
  progress: boolean,
): StorageBrowserTreeRow {
  return {
    kind: "note",
    key: `note:${directoryKey}:${id}`,
    directoryKey,
    depth,
    height: STORAGE_BROWSER_ROW_HEIGHT,
    fact,
    progress,
  };
}

function retryRow(
  directoryKey: StorageBrowserDirectoryKey,
  depth: number,
  failure: StorageBrowserFailure | null,
): StorageBrowserTreeRow {
  return {
    kind: "action",
    key: `action:${directoryKey}:retry`,
    directoryKey,
    depth,
    height: STORAGE_BROWSER_ERROR_ROW_HEIGHT,
    action: "retry",
    label: { tone: "error", message: "storageBrowser.retry" },
    failure: failure ? failureFact(failure) : { tone: "error", message: "storageBrowser.failure.transport" },
    busy: false,
  };
}

function count(value: number): StorageBrowserFactParam {
  return { kind: "count", value };
}

const NO_POSITIONS: ReadonlyMap<BrowserDisplayId, number> = new Map();

/**
 * An instant as ISO text, or `null` when it lies outside what a JavaScript
 * Date represents (±8.64e15 ms). The wire admits any safe integer, so a
 * far-off timestamp is shown as unknown rather than thrown at render.
 */
export function instantIso(unixMs: number): string | null {
  const date = new Date(unixMs);
  return Number.isFinite(date.getTime()) ? date.toISOString() : null;
}

/** Whether an entry is selected, explicitly or by the selection's range. */
export function selectionCovers(
  selection: StorageBrowserSelection,
  entry: BrowserEntry,
  positions: ReadonlyMap<BrowserDisplayId, number>,
): boolean {
  if (selection.explicit.has(entry.displayId)) return true;
  return selection.range !== null && rangeCovers(selection.range, entry, positions);
}

interface RootFact {
  row(directoryKey: StorageBrowserDirectoryKey, depth: number): StorageBrowserTreeRow;
}

/**
 * The Root's own state, stated once at the top of its listing. A Root that
 * waits for a browsing gesture says so and offers one; nothing logs in by
 * being rendered.
 */
function rootStateFacts(status: BrowserViewStatus): RootFact[] {
  const root = status.root;
  const stated = (id: string, fact: StorageBrowserFact, progress = false): RootFact => ({
    row: (key, depth) => note(key, depth, id, fact, progress),
  });
  const offer = (label: MessageKey): RootFact => ({
    row: (key, depth) => ({
      kind: "action",
      key: `action:${key}:reconnect`,
      directoryKey: key,
      depth,
      height: STORAGE_BROWSER_ROW_HEIGHT,
      action: "reconnect",
      label: { tone: "info", message: label },
      failure: null,
      busy: false,
    }),
  });
  switch (root.kind) {
    case "notActivated":
      return [stated("root", { tone: "info", message: "storageBrowser.root.notActivated" }),
        offer("storageBrowser.connect")];
    case "activating":
      return [stated("root", { tone: "info", message: "storageBrowser.root.activating" }, true)];
    case "rebinding":
      return root.phase === "awaitingActivation"
        ? [stated("root", { tone: "warning", message: "storageBrowser.root.awaitingActivation" }),
            offer("storageBrowser.reconnect")]
        : [stated("root", { tone: "info", message: "storageBrowser.root.rebinding" }, true)];
    case "paused":
      return [stated("root", pausedFact(root.issue.code, root.issue.recovery, root.issue.qualificationReason, status.freshness.calibrationMode))];
    case "stopping":
      return [stated("root", { tone: "info", message: "storageBrowser.root.stopping" }, true)];
    case "released":
      return [stated("root", { tone: "info", message: "storageBrowser.root.released" })];
    case "active":
      return [];
  }
}

/** A Root that is listing or about to: active, connecting or reconnecting. */
function rootIsWorking(status: BrowserViewStatus) {
  const root = status.root;
  return root.kind === "active" || root.kind === "activating"
    || (root.kind === "rebinding" && root.phase !== "awaitingActivation");
}

interface DirectoryFact {
  readonly id: string;
  readonly fact: StorageBrowserFact;
  readonly progress: boolean;
}

/**
 * What a listing states below its rows: why it may be behind, whether it is
 * catching up or paused, and every coverage limit — at most one fact per
 * concern, in this order, and nothing at all for a fresh, complete listing.
 */
export function directoryFacts(directory: StorageBrowserDirectory, shown: number, isRoot = false): DirectoryFact[] {
  const projection = directory.projection;
  const status = projection?.status ?? null;
  const facts: DirectoryFact[] = [];
  const add = (id: string, fact: StorageBrowserFact, progress = false) => facts.push({ id, fact, progress });
  if (!projection || !status) {
    add("loading", { tone: "info", message: "storageBrowser.loading" }, true);
    return facts;
  }
  const staleness = projectionStaleness(projection);
  if (staleness !== null) add("updating", { tone: "info", message: "storageBrowser.updating" }, true);
  const freshness = status.freshness.state;
  // The Root's own pause is stated once, above its rows.
  const rootPause = isRoot && status.root.kind === "paused" ? status.root.issue.code : null;
  if (freshness.kind === "paused") {
    if (freshness.issue.code !== rootPause) add("paused", pausedFact(freshness.issue.code, freshness.issue.recovery, freshness.issue.qualificationReason, status.freshness.calibrationMode));
  } else if (freshness.kind === "catchingUp") {
    add("catchingUp", { tone: "info", message: "storageBrowser.catchingUp" }, true);
  } else if (freshness.kind === "stale" && staleness === null) {
    add("stale", { tone: "info", message: "storageBrowser.mayBeOutOfDate" });
  }
  const qualificationReason = status.navigation.qualification.reason;
  const statedQualificationReason = freshness.kind === "paused" ? freshness.issue.qualificationReason
    : isRoot && status.root.kind === "paused" ? status.root.issue.qualificationReason : undefined;
  if (qualificationReason && qualificationReason !== statedQualificationReason) {
    add("qualification", { tone: "warning", message: QUALIFICATION_MESSAGES[qualificationReason] });
  }
  const coverage = status.coverage;
  const progress = coverage.progress;
  if (progress.kind === "coverageLimited") {
    add("limited", { tone: "warning", message: "storageBrowser.coverageLimited", params: { reason: limit(progress.reason) } });
  } else if (progress.kind === "progressLimited") {
    add("limited", {
      tone: "warning",
      message: progress.restartRequired ? "storageBrowser.progressLimitedRestart" : "storageBrowser.progressLimited",
      params: { reason: limit(progress.reason) },
    });
  }
  const traversal = coverage.traversal;
  // A listing that stopped where its next page can continue is ordinary
  // paging: its Show more row says so, with the reason as its description.
  const more = Boolean(projection.view && status.navigation.next);
  if (traversal.kind === "partial" && (traversal.restartRequired || !more)) {
    add("traversal", {
      tone: "warning",
      message: traversal.restartRequired ? "storageBrowser.partialRestart" : "storageBrowser.partial",
      params: { count: count(shown), reason: limit(traversal.reason) },
    });
  } else if (traversal.kind === "truncated") {
    add("traversal", {
      tone: "warning",
      message: "storageBrowser.truncated",
      params: { count: count(shown), reason: limit(traversal.reason) },
    });
  } else if (traversal.kind === "completedTraversal" && traversal.basis.kind === "knownTruncated") {
    add("traversal", { tone: "warning", message: "storageBrowser.serverTruncated" });
  } else if (traversal.kind === "inProgress" && freshness.kind !== "catchingUp" && staleness === null && !more) {
    add("traversal", { tone: "info", message: "storageBrowser.listing" }, true);
  } else if (traversal.kind === "notStarted" && !projection.view && rootIsWorking(status)) {
    // Nothing has listed yet; an inactive or paused Root states why instead.
    add("traversal", { tone: "info", message: "storageBrowser.loading" }, true);
  }
  if (coverage.unrepresentableEntries > 0) {
    add("unrepresentable", {
      tone: "warning",
      message: "storageBrowser.unrepresentable",
      params: { count: count(coverage.unrepresentableEntries) },
    });
  }
  if (coverage.clientSkippedEntries > 0) {
    add("clientSkipped", {
      tone: "warning",
      message: "storageBrowser.clientSkipped",
      params: { count: count(coverage.clientSkippedEntries) },
    });
  }
  if ((coverage.serverSkippedEntries ?? 0) > 0) {
    add("serverSkipped", {
      tone: "warning",
      message: "storageBrowser.serverSkipped",
      params: { count: count(coverage.serverSkippedEntries ?? 0) },
    });
  }
  if (shown === 0 && traversal.kind === "completedTraversal" && !status.navigation.next) {
    const nothing = emptyListingFact(traversal.basis, coverage);
    if (nothing) add("empty", nothing);
  }
  if (directory.updateFailure) {
    add("updateFailed", directory.updateFailure.kind === "refused" && directory.updateFailure.refusal.kind === "pinLimit"
      ? { tone: "warning", message: "storageBrowser.pinLimit" }
      : { tone: "warning", message: "storageBrowser.keepFailed", detail: failureFact(directory.updateFailure) });
  }
  return facts;
}

/**
 * What a completed listing with no rows may say about itself. Only a
 * qualified traversal of the whole folder with nothing omitted proves it
 * empty; a clean server report only says the server reported nothing.
 * Anything else — known truncation, unknown completeness, a narrower
 * qualified scope or any omission — draws no empty-folder conclusion.
 */
function emptyListingFact(
  basis: Extract<BrowserCoverage["traversal"], { kind: "completedTraversal" }>["basis"],
  coverage: BrowserCoverage,
): StorageBrowserFact | null {
  const omitted = coverage.unrepresentableEntries > 0 || coverage.clientSkippedEntries > 0
    || (coverage.serverSkippedEntries ?? 0) > 0;
  if (omitted) return null;
  if (basis.kind === "qualified" && basis.scope.kind === "queriedDirectory") {
    return { tone: "info", message: "storageBrowser.empty" };
  }
  if (basis.kind === "serverReported") return { tone: "info", message: "storageBrowser.serverReportedEmpty" };
  if (basis.kind === "knownTruncated") return null;
  return { tone: "info", message: "storageBrowser.noneListed" };
}

/** How complete a completed traversal is, in the scope its basis proves. */
function completenessMessage(
  basis: Extract<BrowserCoverage["traversal"], { kind: "completedTraversal" }>["basis"],
): MessageKey {
  switch (basis.kind) {
    case "qualified":
      return basis.scope.kind === "queriedDirectory"
        ? "storageBrowser.summary.complete"
        : basis.scope.kind === "keyRange"
          ? "storageBrowser.summary.completeRange"
          : "storageBrowser.summary.completeShown";
    case "serverReported":
      return "storageBrowser.summary.serverReported";
    case "knownTruncated":
      return "storageBrowser.summary.truncated";
    case "unknown":
      return "storageBrowser.summary.completenessUnknown";
  }
}

/**
 * The Root's one-line summary under its header: how much is shown, whether
 * there is more, how complete it is, how it stays current and the last
 * calibration's scope and time. Empty until the Root has a view.
 */
export function rootSummaryFacts(
  directory: StorageBrowserDirectory | undefined,
  protocol?: "sftp",
): StorageBrowserFact[] {
  const projection = directory?.projection;
  const status = projection?.status;
  if (!projection?.view || !status) return [];
  const shown = projection.view.order.length;
  const facts: StorageBrowserFact[] = [
    { tone: "info", message: "storageBrowser.summary.shown", params: { count: count(shown) } },
  ];
  if (status.navigation.next) facts.push({ tone: "info", message: "storageBrowser.summary.more" });
  const traversal = status.coverage.traversal;
  if (traversal.kind === "completedTraversal") facts.push({ tone: "info", message: completenessMessage(traversal.basis) });
  // Disclosed while true: a Root that only updates when asked (HDFS until
  // D3's automatic calibration is accepted), and an S3 Root still on the
  // credentials its mount acquired (D2's transition).
  if (status.freshness.calibrationMode === "explicitAndManualOnly") {
    facts.push({ tone: "info", message: "storageBrowser.summary.manualRefresh" });
  }
  if (status.freshness.leaseAcquisition === "mountedRootGeneration") {
    facts.push({ tone: "info", message: "storageBrowser.summary.mountedCredentials" });
  }
  // SFTP v3 (WP10b): every refresh is a new SSH login with the vault's
  // credential, and the protocol has no object identity, so a same-name
  // replacement between checks is not detected.
  if (protocol === "sftp") {
    if (status.freshness.leaseAcquisition === "freshPerOperation") {
      facts.push({ tone: "info", message: "storageBrowser.summary.sftpPerOperation" });
    }
    facts.push({ tone: "info", message: "storageBrowser.summary.sftpNoIdentity" });
  }
  const calibration = status.freshness.lastCalibration;
  if (calibration) {
    facts.push({
      tone: "info",
      message: calibration.scope.kind === "queriedDirectory"
        ? "storageBrowser.summary.checkedFolder"
        : calibration.scope.kind === "keyRange"
          ? "storageBrowser.summary.checkedRange"
          : "storageBrowser.summary.checkedShown",
      params: { time: { kind: "time", unixMs: calibration.finishedAtUnixMs } },
    });
  }
  return facts;
}

/** "Paused: <reason>" with the recovery native plans as its detail. */
export function pausedFact(code: BrowserErrorCode, recovery: BrowserRecovery, reason?: BrowserQualificationReason, calibration?: BrowserCalibrationMode): StorageBrowserFact {
  const manual = calibration === "explicitAndManualOnly" && (
    recovery === "boundedBackoff" || recovery === "awaitCredentialAvailability"
    || recovery === "budgetedPermissionRecheck" || recovery === "rebuildPass"
    || recovery === "awaitCapacityOrScopeChange"
  );
  return {
    tone: "warning",
    message: "storageBrowser.paused",
    params: { reason: { kind: "message", key: reason ? QUALIFICATION_MESSAGES[reason] : ISSUE_MESSAGES[code] } },
    detail: { tone: "info", message: RECOVERY_MESSAGES[manual ? "explicitRetry" : recovery] },
  };
}

function limit(reason: BrowserLimitReason): StorageBrowserFactParam {
  return { kind: "message", key: LIMIT_MESSAGES[reason] };
}

/** A command failure in words; never the refusal's wire name. */
export function failureFact(failure: StorageBrowserFailure): StorageBrowserFact {
  if (failure.kind === "transport") return { tone: "error", message: "storageBrowser.failure.transport" };
  const refusal = failure.refusal;
  switch (refusal.kind) {
    case "unavailable":
      return pausedFact(refusal.issue.code, refusal.issue.recovery, refusal.issue.qualificationReason, "explicitAndManualOnly");
    case "pinLimit":
      return { tone: "warning", message: "storageBrowser.pinLimit" };
    case "staleDirectoryBinding":
      return { tone: "error", message: "storageBrowser.failure.replaced" };
    case "anchorEvicted":
      // The earlier window left the kept rows and the source cannot seek back.
      if (refusal.relocation === "retainedOnly" || refusal.relocation === "unavailable") {
        return { tone: "info", message: "storageBrowser.earlierNotKept" };
      }
      return { tone: "error", message: "storageBrowser.failure.listingChanged" };
    case "staleViewEpoch":
    case "invalidCursor":
      return { tone: "error", message: "storageBrowser.failure.listingChanged" };
    case "unknownLease":
    case "expiredLease":
    case "wrongOwner":
    case "ownerEpochGone":
      return { tone: "error", message: "storageBrowser.failure.expired" };
    default:
      return { tone: "error", message: "storageBrowser.failure.refused" };
  }
}

/** A notice in words, for the live region and the Explorer's notice line. */
export function noticeFact(notice: StorageBrowserNotice): StorageBrowserFact {
  switch (notice.kind) {
    case "folderClosed":
      return {
        tone: "info",
        message: "storageBrowser.notice.folderClosed",
        params: { name: { kind: "text", value: notice.name }, reason: { kind: "message", key: REMOVAL_MESSAGES[notice.reason] } },
      };
    case "folderReplaced":
      return {
        tone: "info",
        message: "storageBrowser.notice.folderReplaced",
        params: { name: { kind: "text", value: notice.name } },
      };
    case "focusLeft":
      return {
        tone: "info",
        message: "storageBrowser.notice.focusLeft",
        params: { name: { kind: "text", value: notice.name }, reason: { kind: "message", key: REMOVAL_MESSAGES[notice.reason] } },
      };
    case "selectionReduced":
      return { tone: "info", message: "storageBrowser.notice.selectionReduced", params: { count: count(notice.count) } };
    case "tooManyFolders":
      return { tone: "warning", message: "storageBrowser.notice.tooManyFolders", params: { count: count(notice.limit) } };
    case "selectionLimit":
      return { tone: "warning", message: "storageBrowser.notice.selectionLimit", params: { count: count(notice.limit) } };
    case "halted":
      return { tone: "error", message: "storageBrowser.notice.halted" };
  }
}

const ISSUE_MESSAGES: Record<BrowserErrorCode, MessageKey> = {
  credentialUnavailable: "storageBrowser.issue.credentialUnavailable",
  unauthorized: "storageBrowser.issue.unauthorized",
  revoked: "storageBrowser.issue.revoked",
  expired: "storageBrowser.issue.expired",
  permissionDenied: "storageBrowser.issue.permissionDenied",
  endpointUnavailable: "storageBrowser.issue.endpointUnavailable",
  throttled: "storageBrowser.issue.throttled",
  operationExpired: "storageBrowser.issue.operationExpired",
  trustChanged: "storageBrowser.issue.trustChanged",
  protocol: "storageBrowser.issue.protocol",
  limit: "storageBrowser.issue.limit",
  unsupportedPath: "storageBrowser.issue.unsupportedPath",
  notFound: "storageBrowser.issue.notFound",
  cancelled: "storageBrowser.issue.cancelled",
  continuationInvalid: "storageBrowser.issue.continuationInvalid",
  feedGap: "storageBrowser.issue.feedGap",
  unknownCause: "storageBrowser.issue.unknownCause",
};

const RECOVERY_MESSAGES: Record<BrowserRecovery, MessageKey> = {
  boundedBackoff: "storageBrowser.recovery.boundedBackoff",
  awaitCredentialAvailability: "storageBrowser.recovery.awaitCredentialAvailability",
  authenticationPaused: "storageBrowser.recovery.authenticationPaused",
  awaitUserActivation: "storageBrowser.recovery.awaitUserActivation",
  awaitTrustRepair: "storageBrowser.recovery.awaitTrustRepair",
  budgetedPermissionRecheck: "storageBrowser.recovery.budgetedPermissionRecheck",
  rebuildPass: "storageBrowser.recovery.rebuildPass",
  awaitCapacityOrScopeChange: "storageBrowser.recovery.awaitCapacityOrScopeChange",
  explicitRetry: "storageBrowser.recovery.explicitRetry",
  terminal: "storageBrowser.recovery.terminal",
};

const LIMIT_MESSAGES: Record<BrowserLimitReason, MessageKey> = {
  entries: "storageBrowser.limit.entries",
  bytes: "storageBrowser.limit.bytes",
  deadline: "storageBrowser.limit.deadline",
  requests: "storageBrowser.limit.requests",
  residentCapacity: "storageBrowser.limit.residentCapacity",
  pinCapacity: "storageBrowser.limit.pinCapacity",
  directoryCapacity: "storageBrowser.limit.directoryCapacity",
  protocolInput: "storageBrowser.limit.protocolInput",
  unrepresentableEntries: "storageBrowser.limit.unrepresentableEntries",
  serverTruncation: "storageBrowser.limit.serverTruncation",
  continuationLost: "storageBrowser.limit.continuationLost",
  backpressure: "storageBrowser.limit.backpressure",
  authorization: "storageBrowser.limit.authorization",
  resourceCapacity: "storageBrowser.limit.resourceCapacity",
  quarantineCapacity: "storageBrowser.limit.quarantineCapacity",
  repeatedNoProgress: "storageBrowser.limit.repeatedNoProgress",
  cancelled: "storageBrowser.limit.cancelled",
  sourceFailure: "storageBrowser.limit.sourceFailure",
};

const REMOVAL_MESSAGES: Record<BrowserRemovalReason | "notListed" | "notNavigable", MessageKey> = {
  absentInAuthorizedView: "storageBrowser.removal.absentInAuthorizedView",
  notObservedInQualifiedRange: "storageBrowser.removal.notObservedInQualifiedRange",
  serverReportedWithdrawal: "storageBrowser.removal.serverReportedWithdrawal",
  filtered: "storageBrowser.removal.filtered",
  windowEvicted: "storageBrowser.removal.windowEvicted",
  directoryRebound: "storageBrowser.removal.directoryRebound",
  notListed: "storageBrowser.removal.notListed",
  notNavigable: "storageBrowser.removal.notNavigable",
};

const QUALIFICATION_MESSAGES: Record<BrowserQualificationReason, MessageKey> = {
  machineListingUnavailable: "storageBrowser.qualification.machineListingUnavailable",
  directoryBucketNotQualified: "storageBrowser.qualification.directoryBucketNotQualified",
  rsaHostKeyNotQualified: "storageBrowser.qualification.rsaHostKeyNotQualified",
  compatibleEndpointConsistencyUnknown: "storageBrowser.qualification.compatibleEndpointConsistencyUnknown",
  tlsListingNotQualified: "storageBrowser.qualification.tlsListingNotQualified",
  localNetworkVolumePolling: "storageBrowser.qualification.localNetworkVolumePolling",
  localWatchUnavailablePolling: "storageBrowser.qualification.localWatchUnavailablePolling",
};
