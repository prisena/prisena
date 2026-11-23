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
  BrowserLayoutHint,
  BrowserRecovery,
  BrowserQualificationReason,
  BrowserRemovalReason,
  BrowserViewStatus,
  BrowserSourceCopy,
  RemoteRootFileOpen,
} from "../../generated/wire/types";
import type { MessageKey } from "../../i18n";
import type { WorkspaceRoot } from "../../types";
import { formatLabelKey, presentedPluginManifests, remoteRangeFileFormats } from "../../formats/frontend/targetPresentation";
import { isHostRangeTransport } from "../../workbench/sourceAccessPresentation";
import type { FormatId } from "../../formats/frontend/catalog";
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
  | { readonly kind: "bytes"; readonly value: number }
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

export type StorageBrowserAction = "showMore" | "showEarlier" | "retry" | "reconnect" | "openConnections";

/** The Root's source protocol where its facts read differently (WP10b, WP11b). */
export type StorageBrowserProtocol = "sftp" | "ftps" | "hdfs";

export interface StorageBrowserRowOptions {
  readonly protocol?: StorageBrowserProtocol;
  /** A supported remote source; native alone decides whether a hint exists. */
  readonly layoutHints?: boolean;
  /** The Window can show its Connections view (the unlock and trust path). */
  readonly canShowConnections?: boolean;
}

/** Layout hints are only presented on the remote source kinds selected by ADR-0244. */
export function storageBrowserShowsLayoutHints(root: Pick<WorkspaceRoot, "kind" | "remote">): boolean {
  if (root.kind === "localDirectory") return false;
  switch (root.remote?.transport) {
    case "httpsSystemTrust": case "httpCleartext": case "sshPinnedHostKey": case "ftpsPinnedCertificate": return true;
    default: return false;
  }
}

/** Never expose Begin staging, another directory's status, or absent/negative guesses. */
export function committedLayoutHint(directory: StorageBrowserDirectory | undefined): BrowserLayoutHint | undefined {
  return directory?.projection?.view ? directory.projection.status?.layoutHint : undefined;
}

const LAYOUT_CALLABILITY_MESSAGES = {
  unsupported: "storageBrowser.layout.unsupported",
  notQualified: "storageBrowser.layout.notQualified",
  supported: "storageBrowser.layout.supported",
  unknown: "storageBrowser.layout.unknown",
  disallowed: "storageBrowser.layout.disallowed",
} satisfies Record<BrowserLayoutHint["formats"][number]["callability"], MessageKey>;

/** Names come from the selected catalog; callability remains the native fact. */
export function layoutHintFacts(hint: BrowserLayoutHint): StorageBrowserFact[] {
  return [{ tone: "info", message: hint.formats.length === 1 ? "storageBrowser.layout.single" : "storageBrowser.layout.multiple" },
    ...hint.formats.map((candidate): StorageBrowserFact => {
      const label = formatLabelKey(candidate.formatId);
      return { tone: "info", message: LAYOUT_CALLABILITY_MESSAGES[candidate.callability], params: {
        format: label ? { kind: "message", key: label } : { kind: "text", value: candidate.formatId },
      } };
    })];
}

/**
 * The Root's protocol where the Explorer words it differently, read from its
 * transport and never from its kind: SFTP and FTPS both mount a
 * `remoteDirectory` (WP10b review; WP11b).
 */
export function storageBrowserProtocol(root: Pick<WorkspaceRoot, "remote">): StorageBrowserProtocol | undefined {
  switch (root.remote?.transport) {
    case "sshPinnedHostKey": return "sftp";
    case "ftpsPinnedCertificate": return "ftps";
    case "hdfsGssapiPrivacy":
    case "hdfsKerberos":
    case "hdfsSimple": return "hdfs";
    default: return undefined;
  }
}

/** The kind label beside a Root's name in the Explorer header. */
export function rootKindLabel(root: Pick<WorkspaceRoot, "remote">): MessageKey {
  if (root.remote?.transport === "httpCleartext") return "connections.httpCleartext";
  const protocol = storageBrowserProtocol(root);
  if (protocol === "sftp") return "explorer.sftp";
  if (protocol === "ftps") return "explorer.ftps";
  if (protocol === "hdfs") return "storageBrowser.hdfs.rootKind";
  return root.remote !== undefined ? "explorer.remote" : "explorer.local";
}

/** Presentation eligibility only; native still admits the source and consent. */
export function storageBrowserOpensFiles(root: Pick<WorkspaceRoot, "remote">): boolean {
  if (!root.remote) return true;
  if (root.remote.transport === "hdfsGssapiPrivacy") return false;
  if (isHostRangeTransport(root.remote.transport)) return root.remote.fileOpen.kind === "direct";
  return root.remote.fileOpen.kind === "direct"
    || (root.remote.fileOpen.kind === "copy" && storageBrowserProtocol(root) !== undefined);
}

export interface StorageBrowserFileAction {
  readonly kind: "direct" | "copy";
  readonly disabled: boolean;
  readonly formatId?: FormatId;
  readonly copy?: BrowserSourceCopy;
  readonly description?: StorageBrowserFact;
  readonly disabledReason?: StorageBrowserFact;
}

/**
 * Remote candidates are native's declared-extension recognition, not a body
 * probe. Join that evidence to the selected generated declarations' sources;
 * neither a filename heuristic nor a per-format allowlist grants copy Open.
 */
export function storageBrowserFileAction(
  root: Pick<WorkspaceRoot, "remote">,
  entry: BrowserEntry,
  manifests: readonly {
    readonly formatId: string;
    readonly targetShape: string;
    readonly sources: readonly string[];
  }[] = presentedPluginManifests(),
): StorageBrowserFileAction | null {
  if (!storageBrowserOpensFiles(root)) return null;
  if (isHostRangeTransport(root.remote?.transport)) {
    if (entry.kind !== "file") return null;
    const hints = remoteRangeFileFormats(entry.name.display);
    return hints.length === 1 ? { kind: "direct", disabled: false, formatId: hints[0].formatId } : null;
  }
  if (entry.recognition.kind !== "candidates") return null;
  const fileOpen = root.remote?.fileOpen;
  if (fileOpen?.kind !== "copy") return { kind: "direct", disabled: false };
  if (entry.kind !== "file") return null;
  const candidates = entry.recognition.candidates;
  if (!manifests.some((manifest) => manifest.targetShape === "file"
    && manifest.sources.includes("capturedCopy")
    && candidates.some((candidate) => candidate.formatId === manifest.formatId))) return null;
  const copy: BrowserSourceCopy = { limitBytes: fileOpen.limitBytes };
  const disabledReason: StorageBrowserFact | undefined = entry.size === undefined
    ? { tone: "warning", message: "storageBrowser.copy.failure.captureSizeUnavailable" }
    : entry.size > copy.limitBytes
      ? { tone: "warning", message: "storageBrowser.copy.tooLarge", params: {
          limit: { kind: "bytes", value: copy.limitBytes }, size: { kind: "count", value: entry.size },
        } }
      : undefined;
  return {
    kind: "copy", copy, disabled: disabledReason !== undefined,
    ...(entry.size === undefined || disabledReason ? {} : {
      description: { tone: "info", message: "storageBrowser.copy.description", params: { size: { kind: "bytes", value: entry.size } } },
    }),
    ...(disabledReason ? { disabledReason } : {}),
  };
}

/** A request-time display hint, with no username, path or endpoint authority. */
export function storageBrowserCopyServer(root: Pick<WorkspaceRoot, "remote" | "displayPath">): string | undefined {
  const protocol = storageBrowserProtocol(root);
  if ((protocol !== "sftp" && protocol !== "ftps") || root.remote?.fileOpen.kind !== "copy") return undefined;
  try {
    const address = new URL(root.displayPath);
    return address.protocol === `${protocol}:` && address.hostname !== "" ? address.host : undefined;
  } catch { return undefined; }
}

/** Exhaustive over the Rust-generated subset; unknown future failures stay readable. */
export const OPEN_COPY_FAILURE_MESSAGES = {
  credentialUnavailable: "storageBrowser.copy.failure.credentialUnavailable",
  trustChanged: "storageBrowser.copy.failure.trustChanged",
  unauthorized: "storageBrowser.copy.failure.unauthorized",
  connectionAttemptLimit: "storageBrowser.copy.failure.connectionAttemptLimit",
  captureTooLarge: "storageBrowser.copy.failure.captureTooLarge",
  captureSizeUnavailable: "storageBrowser.copy.failure.captureSizeUnavailable",
  captureWitnessUnavailable: "storageBrowser.copy.failure.captureWitnessUnavailable",
  captureDiskSpace: "storageBrowser.copy.failure.captureDiskSpace",
  captureQuota: "storageBrowser.copy.failure.captureQuota",
  captureBusy: "storageBrowser.copy.failure.captureBusy",
  captureNotRegularFile: "storageBrowser.copy.failure.captureNotRegularFile",
  sourceUnavailable: "storageBrowser.copy.failure.sourceUnavailable",
  sourceAccessDenied: "storageBrowser.copy.failure.sourceAccessDenied",
  sourceChangedDuringCapture: "storageBrowser.copy.failure.sourceChangedDuringCapture",
  captureIncomplete: "storageBrowser.copy.failure.captureIncomplete",
  captureTlsNotQualified: "storageBrowser.copy.failure.captureTlsNotQualified",
  protocol: "storageBrowser.copy.failure.protocol",
  endpointUnavailable: "storageBrowser.copy.failure.endpointUnavailable",
  captureDeadline: "storageBrowser.copy.failure.captureDeadline",
  revoked: "storageBrowser.copy.failure.revoked",
  connectionChanged: "storageBrowser.copy.failure.connectionChanged",
  canceled: "storageBrowser.copy.failure.canceled",
  unsupportedPath: "storageBrowser.copy.failure.unsupportedPath",
  captureStorageUnavailable: "storageBrowser.copy.failure.captureStorageUnavailable",
  vaultCanceled: "storageBrowser.copy.failure.vaultCanceled",
} as const satisfies Record<string, MessageKey>;

export function openCopyFailureKey(code: string): MessageKey {
  return Object.hasOwn(OPEN_COPY_FAILURE_MESSAGES, code)
    ? OPEN_COPY_FAILURE_MESSAGES[code as keyof typeof OPEN_COPY_FAILURE_MESSAGES]
    : "storageBrowser.copy.failure.unknown";
}

/**
 * A failed Storage Browser Open in words; never the native code. An entry
 * whose source cannot open yet says so rather than asking for a refresh.
 */
export function browserOpenFailureKey(code: string): MessageKey {
  switch (code) {
    case "sourceProtectionInsufficient": return "operationFailure.sourceProtectionInsufficient";
    case "resourceLimit":
    case "storageBrowserCapacityUnavailable": return "storageBrowser.openCapacity";
    case "storageBrowserRevoked": return "storageBrowser.openRevoked";
    case "storageBrowserErasureCoded": return "failure.shared.hdfsErasureCoded";
    case "storageBrowserEncryptionZone": return "failure.shared.hdfsEncryptionZone";
    case "storageBrowserOpenUnavailable": return "storageBrowser.openUnavailable";
    default: return "storageBrowser.openFailed";
  }
}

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
      /** Positive facts of this expanded directory's own committed lease. */
      readonly layoutHint?: BrowserLayoutHint;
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
export function flattenStorageBrowser(
  snapshot: StorageBrowserSnapshot,
  depth = 1,
  options: StorageBrowserRowOptions = {},
): StorageBrowserTreeRow[] {
  const rows = flattenRows(snapshot, depth, options.layoutHints ?? false);
  const shown = options.protocol === "sftp" ? rows.map(sftpRow)
    : options.protocol === "ftps" ? rows.map(ftpsRow)
    : options.protocol === "hdfs" ? rows.map(hdfsRow)
    : rows;
  return options.canShowConnections ? withConnectionsOffers(shown) : shown;
}

function flattenRows(snapshot: StorageBrowserSnapshot, depth: number, layoutHints: boolean): StorageBrowserTreeRow[] {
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
      const layoutHint = layoutHints && expanded && childKey !== null
        ? committedLayoutHint(snapshot.directories.get(childKey)) : undefined;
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
        ...(layoutHint ? { layoutHint } : {}),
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
            ? { detail: { tone: "info", message: traversal.restartRequired ? "storageBrowser.moreObserved" : "storageBrowser.morePaused", params: { reason: limit(traversal.reason) } } }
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
  if (traversal.kind === "partial" && traversal.reason === "unrepresentableEntries") {
    // The listing ended; only names the client could not represent or read
    // are missing (WP11b review F2: the core no longer calls this a server
    // truncation). The counts follow as their own facts.
    add("traversal", {
      tone: "warning",
      message: "storageBrowser.namesOmitted",
      params: { count: count(shown) },
    });
  } else if (traversal.kind === "partial" && (traversal.restartRequired || !more)) {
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
  protocol?: StorageBrowserProtocol,
  fileOpen?: RemoteRootFileOpen,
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
  if (traversal.kind === "completedTraversal") {
    facts.push({ tone: "info", message: protocol === "ftps"
      ? ftpsCompletenessMessage(traversal.basis)
      : completenessMessage(traversal.basis) });
  }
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
  // credential, the protocol has no object identity, so a same-name
  // replacement between checks is not detected.
  if (protocol === "sftp") {
    if (status.freshness.leaseAcquisition === "freshPerOperation") {
      facts.push({ tone: "info", message: "storageBrowser.summary.sftpPerOperation" });
    }
    facts.push({ tone: "info", message: "storageBrowser.summary.sftpNoIdentity" });
    if (fileOpen?.kind === "copy") facts.push({ tone: "info", message: "storageBrowser.summary.sftpNoOpen",
      params: { limit: { kind: "bytes", value: fileOpen.limitBytes } } });
    else if (fileOpen?.kind === "none") facts.push({ tone: "info", message: "storageBrowser.openUnavailable" });
  }
  // FTPS (WP11b): every refresh opens a new TLS control connection and
  // signs in again with the vault's password; FTP has no object identity
  // across connections, so a same-name replacement between checks is not
  // detected.
  if (protocol === "ftps") {
    if (status.freshness.leaseAcquisition === "freshPerOperation") {
      facts.push({ tone: "info", message: "storageBrowser.summary.ftpsPerOperation" });
    }
    facts.push({ tone: "info", message: "storageBrowser.summary.ftpsNoIdentity" });
    if (fileOpen?.kind === "copy") facts.push({ tone: "info", message: "storageBrowser.summary.ftpsNoOpen",
      params: { limit: { kind: "bytes", value: fileOpen.limitBytes } } });
    else if (fileOpen?.kind === "none") facts.push({ tone: "info", message: "storageBrowser.openUnavailable" });
  }
  if (protocol === "hdfs") {
    if (status.freshness.leaseAcquisition === "freshPerOperation") {
      facts.push({ tone: "info", message: "storageBrowser.hdfs.perOperation" });
    }
    facts.push({ tone: "info", message: "storageBrowser.hdfs.serverReported" });
    if (fileOpen?.kind === "none") facts.push({ tone: "info", message: "storageBrowser.hdfs.noOpen" });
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
    // A locked vault is never fixed by refreshing: name the unlock (WP10b).
    detail: {
      tone: "info",
      message: code === "credentialUnavailable"
        ? "storageBrowser.recovery.unlockVault"
        : RECOVERY_MESSAGES[manual ? "explicitRetry" : recovery],
    },
  };
}

/**
 * SFTP's own words for facts the generic tables word for every source
 * (WP10b review): a host key that needs review (never "changed" for a first
 * contact), the per-Connection connection-attempt budget behind a limit, and
 * the SFTP v3 status that cannot tell a missing path from a permission
 * problem. Applied to every fact of an SFTP Root, details included.
 */
export function sftpFact(fact: StorageBrowserFact): StorageBrowserFact {
  const reason = fact.params?.reason;
  const issue = reason?.kind === "message" ? reason.key : undefined;
  const reasonKey = issue ? SFTP_ISSUE_MESSAGES[issue] : undefined;
  // A limit names the attempt budget even where a refused gesture's
  // recovery would only say to refresh.
  const detailKey = issue === "storageBrowser.issue.limit" ? "storageBrowser.recovery.sftpAttempts"
    : fact.detail ? SFTP_DETAIL_MESSAGES[fact.detail.message] : undefined;
  return {
    ...fact,
    ...(reasonKey ? { params: { ...fact.params, reason: { kind: "message", key: reasonKey } } } : {}),
    ...(fact.detail
      ? { detail: detailKey ? { ...fact.detail, message: detailKey } : sftpFact(fact.detail) }
      : {}),
  };
}

const SFTP_ISSUE_MESSAGES: Partial<Record<MessageKey, MessageKey>> = {
  "storageBrowser.issue.trustChanged": "storageBrowser.issue.sftpHostKeyReview",
  "storageBrowser.issue.unknownCause": "storageBrowser.issue.sftpServerStatus",
};

const SFTP_DETAIL_MESSAGES: Partial<Record<MessageKey, MessageKey>> = {
  "storageBrowser.recovery.awaitTrustRepair": "storageBrowser.recovery.sftpHostKeyReview",
  "storageBrowser.recovery.awaitCapacityOrScopeChange": "storageBrowser.recovery.sftpAttempts",
};

/**
 * How complete an FTPS listing is, in FTPS's words: an authenticated end
 * (TLS close_notify, then 226/250) is only what the server reported, so the
 * Explorer mirrors it. A truncation notice or an omitted name never ends a
 * Pass as completed (the core reports it as Partial), so only the server
 * report has FTPS words here.
 */
function ftpsCompletenessMessage(
  basis: Extract<BrowserCoverage["traversal"], { kind: "completedTraversal" }>["basis"],
): MessageKey {
  return basis.kind === "serverReported" ? "storageBrowser.summary.ftpsServerReported" : completenessMessage(basis);
}

/**
 * FTPS's own words for facts the generic tables word for every source
 * (WP11b, the WP10b review rule and its review fixes): a certificate that
 * could not be verified (true for a first contact, a change, a key that was
 * not proven and an unusable certificate alike; never "changed"), an
 * unknown cause that never claims a 550 happened, the per-Connection
 * connection-attempt budget behind a limit, the v1 policy's NotQualified
 * reasons (no MLSD; TLS, data-channel protection or a data certificate),
 * and FTPS's truncation and omitted-name endings. Applied to every fact of
 * an FTPS Root, details included.
 */
export function ftpsFact(fact: StorageBrowserFact): StorageBrowserFact {
  const qualified = FTPS_QUALIFICATION_REASONS[fact.message];
  if (qualified) {
    return { ...fact, message: "storageBrowser.issue.ftpsNotQualified", params: { reason: { kind: "message", key: qualified } } };
  }
  const reason = fact.params?.reason;
  const issue = reason?.kind === "message" ? reason.key : undefined;
  // A server truncation notice ends a legal FTPS listing; it never "stopped early".
  if (fact.message === "storageBrowser.partialRestart" && issue === "storageBrowser.limit.serverTruncation") {
    return { ...fact, message: "storageBrowser.issue.ftpsServerTruncated", params: { count: fact.params?.count ?? { kind: "count", value: 0 } } };
  }
  const message = FTPS_FACT_MESSAGES[fact.message] ?? fact.message;
  const reasonKey = issue ? FTPS_ISSUE_MESSAGES[issue] ?? FTPS_QUALIFICATION_REASONS[issue] : undefined;
  // A limit names the attempt budget even where a refused gesture's
  // recovery would only say to refresh.
  const detailKey = issue === "storageBrowser.issue.limit" ? "storageBrowser.recovery.ftpsAttempts"
    : fact.detail ? FTPS_DETAIL_MESSAGES[fact.detail.message] : undefined;
  return {
    ...fact,
    message,
    ...(reasonKey ? { params: { ...fact.params, reason: { kind: "message", key: reasonKey } } } : {}),
    ...(fact.detail
      ? { detail: detailKey ? { ...fact.detail, message: detailKey } : ftpsFact(fact.detail) }
      : {}),
  };
}

const FTPS_ISSUE_MESSAGES: Partial<Record<MessageKey, MessageKey>> = {
  "storageBrowser.issue.trustChanged": "storageBrowser.issue.ftpsCertificateReview",
  "storageBrowser.issue.unknownCause": "storageBrowser.issue.ftpsServerStatus",
};

/**
 * The two v1 FTPS NotQualified reasons the contract carries, as phrases.
 * The TLS one covers AUTH TLS, PBSZ/PROT P and a mismatched data
 * certificate alike (separating them needs a contract change); Check Path
 * tells which.
 */
const FTPS_QUALIFICATION_REASONS: Partial<Record<MessageKey, MessageKey>> = {
  "storageBrowser.qualification.machineListingUnavailable": "storageBrowser.issue.ftpsNoMachineListing",
  "storageBrowser.qualification.tlsListingNotQualified": "storageBrowser.issue.ftpsTlsRefused",
};

const FTPS_FACT_MESSAGES: Partial<Record<MessageKey, MessageKey>> = {
  "storageBrowser.namesOmitted": "storageBrowser.issue.ftpsNamesOmitted",
};

const FTPS_DETAIL_MESSAGES: Partial<Record<MessageKey, MessageKey>> = {
  "storageBrowser.recovery.awaitTrustRepair": "storageBrowser.recovery.ftpsCertificateReview",
  "storageBrowser.recovery.awaitCapacityOrScopeChange": "storageBrowser.recovery.ftpsAttempts",
};

function hdfsFact(fact: StorageBrowserFact): StorageBrowserFact {
  const reason = fact.params?.reason;
  const repair = reason?.kind !== "message" ? undefined
    : reason.key === "storageBrowser.issue.unauthorized" ? "storageBrowser.hdfs.authenticationRecovery"
    : reason.key === "storageBrowser.issue.trustChanged" ? "storageBrowser.hdfs.protectionRecovery" : undefined;
  return {
    ...fact,
    ...(fact.detail ? { detail: repair
      ? { ...fact.detail, message: repair }
      : hdfsFact(fact.detail) } : {}),
  };
}

function hdfsRow(row: StorageBrowserTreeRow): StorageBrowserTreeRow {
  switch (row.kind) {
    case "note": return { ...row, fact: hdfsFact(row.fact) };
    case "action": return { ...row, label: hdfsFact(row.label), failure: row.failure ? hdfsFact(row.failure) : null };
    case "entry": return row;
  }
}

function ftpsRow(row: StorageBrowserTreeRow): StorageBrowserTreeRow {
  switch (row.kind) {
    case "note":
      return { ...row, fact: ftpsFact(row.fact) };
    case "action":
      return { ...row, label: ftpsFact(row.label), failure: row.failure ? ftpsFact(row.failure) : null };
    case "entry":
      return row;
  }
}

function sftpRow(row: StorageBrowserTreeRow): StorageBrowserTreeRow {
  switch (row.kind) {
    case "note":
      return { ...row, fact: sftpFact(row.fact) };
    case "action":
      return { ...row, label: sftpFact(row.label), failure: row.failure ? sftpFact(row.failure) : null };
    case "entry":
      return row;
  }
}

/** Whether a fact, or any detail under it, asks for the vault to be unlocked. */
function lockedVault(fact: StorageBrowserFact | null | undefined): boolean {
  if (!fact) return false;
  return fact.message === "storageBrowser.recovery.unlockVault" || lockedVault(fact.detail);
}

/**
 * After the first fact of a listing that a locked vault stops, an action
 * that shows the Window's Connections view, where the vault is unlocked
 * (WP10b review). One per listing: a second offer would say nothing new.
 */
function withConnectionsOffers(rows: StorageBrowserTreeRow[]): StorageBrowserTreeRow[] {
  const offered: StorageBrowserTreeRow[] = [];
  const listings = new Set<StorageBrowserDirectoryKey>();
  for (const row of rows) {
    offered.push(row);
    const locked = row.kind === "note" ? lockedVault(row.fact)
      : row.kind === "action" ? lockedVault(row.failure) || lockedVault(row.label)
      : false;
    if (!locked || listings.has(row.directoryKey)) continue;
    listings.add(row.directoryKey);
    offered.push({
      kind: "action",
      key: `action:${row.directoryKey}:openConnections`,
      directoryKey: row.directoryKey,
      depth: row.depth,
      height: STORAGE_BROWSER_ROW_HEIGHT,
      action: "openConnections",
      label: { tone: "info", message: "storageBrowser.openConnections" },
      failure: null,
      busy: false,
    });
  }
  return offered;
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
  hdfsErasureCoded: "failure.shared.hdfsErasureCoded",
  hdfsEncryptionZone: "failure.shared.hdfsEncryptionZone",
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
