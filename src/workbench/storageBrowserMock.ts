/**
 * The Browser Mock's Storage Browser: a scripted stand-in for native's
 * observation core behind the same port WP7 will implement over Tauri.
 *
 * It exists to show the projection — paging, eviction, a segmented snapshot,
 * catching up, pauses, coverage limits, a reset and a Root waiting for a
 * browsing gesture — in `bun run dev:browser`. It proves presentation only:
 * no native observation, source, credential or acceptance claim rests on it.
 * Every event it sends is a generated wire type, encoded as JSON text the way
 * native's Channel would carry it, and it keeps the protocol's own rules
 * (sequences, bases, ACK bounds, the request-sequence ledger) so the
 * controller meets the same refusals it would meet natively.
 *
 * Enabled only in the development realm, outside Tauri, with
 * `?storageBrowser=mock`; `&storageBrowserScenario=` selects `rebinding`,
 * `notActivated`, `paused` or `reset` for the Root. `openCopy` seeds trusted
 * SFTP/FTPS Mounts and opens one Root (`openCopyProtocol=sftp|ftps`). Add
 * `&layoutHints=1` to that scenario for illustrative Root/directory hints;
 * these are recorded mock facts, never a renderer-side marker matcher.
 */
import type {
  BrowserAckRequest,
  BrowserAdvanceRequest,
  BrowserCommandReceipt,
  BrowserCommandRefusal,
  BrowserComparator,
  BrowserCoverage,
  BrowserDisplayId,
  BrowserEntry,
  BrowserEvent,
  BrowserEventBody,
  BrowserFreshnessState,
  BrowserLayoutHint,
  BrowserObserveRequest,
  BrowserReceiptOutcome,
  BrowserReleaseRequest,
  BrowserRemoval,
  BrowserResetRequest,
  BrowserRootState,
  BrowserViewStatus,
} from "../generated/wire/types";
import {
  BROWSER_MOCK_COPY_LIMIT_BYTES,
  browserFtpsRootTrusted,
  browserSftpRootTrusted,
  browserHdfsRoot,
  forgetBrowserStorageView,
  rememberBrowserStorageView,
} from "../api/browserFixtures";
import { BROWSER_MOCK_RECORDINGS_SERVED } from "../api/browserMockRecordings";
import { isTauri } from "../api/realm";
import { utf8ByteLength } from "../api/wire";
import type { StorageBrowserPort } from "./storageBrowserCommands";

export type StorageBrowserMockScenario = "default" | "rebinding" | "notActivated" | "paused" | "reset" | "openCopy";

export interface StorageBrowserMockOptions {
  readonly scenario?: StorageBrowserMockScenario;
  /** Presentation-only positive facts for the existing remote Root specimen. */
  readonly layoutHints?: boolean;
  /** Runs a delivery later; the Browser Mock uses a timer, a test steps it by hand. */
  readonly schedule?: (run: () => void, delayMs: number) => void;
  readonly now?: () => number;
}

type Behavior = "plain" | "large" | "live" | "locked" | "limited" | "server" | "unordered";

interface MockNode {
  readonly id: number;
  readonly name: string;
  readonly kind: "file" | "directory";
  readonly size?: number;
  readonly formatId?: string;
  readonly behavior: Behavior;
  readonly children: MockNode[];
  readonly layoutHint?: BrowserLayoutHint;
}

interface MockLease {
  readonly id: string;
  readonly node: MockNode;
  epoch: number;
  sequence: number;
  /** Retained window [start, end) of the directory's source-ordered children. */
  start: number;
  end: number;
  /** Atomic view boundaries of this epoch native would accept an ACK for. */
  boundaries: Set<number>;
  acknowledged: number;
  root: BrowserRootState;
  freshness: BrowserFreshnessState;
  calibratedAt: number;
  liveAdded: number;
  /**
   * One of the preview's FTPS Roots (WP11b review): listed only once its
   * certificate is trusted, and then at most what the server reported.
   */
  ftps: boolean;
  sftp: boolean;
  hdfs: boolean;
  rootId: string;
}

/** The most rows one lease keeps; advancing past it evicts the earliest. */
const MOCK_WINDOW_LIMIT = 150;
const MOCK_RECEIPTS = 64;
/** The live directory stops growing here, however often it is reopened. */
const MOCK_LIVE_LIMIT = 12;
const MOCK_MTIME = Date.UTC(2026, 9, 28, 9, 30) / 1000;

let nextNodeId = 1;

function node(name: string, kind: MockNode["kind"], behavior: Behavior = "plain", children: MockNode[] = [],
  size?: number): MockNode {
  return {
    id: nextNodeId++,
    name,
    kind,
    behavior,
    children,
    ...(size !== undefined ? { size } : {}),
    ...(name.endsWith(".parquet") ? { formatId: "parquet" } : {}),
  };
}

function file(name: string, size = 48_211) {
  return node(name, "file", "plain", [], size);
}

function mockTree(): MockNode {
  nextNodeId = 1;
  const large = Array.from({ length: 1_200 }, (_, index) => file(`part-${String(index).padStart(5, "0")}.parquet`,
    96_000 + index * 37));
  const unordered = Array.from({ length: 30 }, (_, index) => file(`shard-${(index * 7919) % 97}.parquet`, 12_000 + index));
  return node("Data", "directory", "plain", [
    node("archive", "directory", "plain", [
      node("2025", "directory", "plain", [file("green_tripdata_2025-12.parquet"), file("yellow_tripdata_2025-12.parquet")]),
      file("README.txt", 812),
    ]),
    node("large", "directory", "large", large),
    node("limited", "directory", "limited", Array.from({ length: 6 }, (_, index) => file(`event-${index}.json`, 2_048))),
    node("live", "directory", "live", [file("ingest-001.parquet"), file("ingest-002.parquet")]),
    node("locked", "directory", "locked", [file("secrets-index.parquet"), file("vault-report.parquet")]),
    node("server", "directory", "server", [file("export-a.parquet"), file("export-b.parquet"), file("export-c.parquet")]),
    node("unordered", "directory", "unordered", unordered),
    file("fhv_tripdata_2025-12.parquet", 1_203_998),
    file("notes.txt", 1_024),
    file("prisena-demo.parquet", 311_412),
  ]);
}

const hex = (text: string) => [...new TextEncoder().encode(text)].map((byte) => byte.toString(16).padStart(2, "0")).join("");

/** Children in the source's order: unsigned UTF-8 bytes, or as stored for an unordered one. */
function sourceOrder(directory: MockNode, hdfs = false): MockNode[] {
  if (directory.behavior === "unordered" && !hdfs) return directory.children;
  return [...directory.children].sort((left, right) => {
    if (hdfs) {
      const a = new TextEncoder().encode(left.name);
      const b = new TextEncoder().encode(right.name);
      for (let index = 0; index < Math.min(a.length, b.length); index += 1) {
        const signedA = (a[index] << 24) >> 24;
        const signedB = (b[index] << 24) >> 24;
        if (signedA !== signedB) return signedA - signedB;
      }
      return a.length - b.length;
    }
    const a = hex(left.name);
    const b = hex(right.name);
    return a < b ? -1 : a > b ? 1 : 0;
  });
}

function comparatorOf(directory: MockNode): BrowserComparator {
  return directory.behavior === "unordered" ? "noGlobalOrder" : "utf8UnsignedBytes";
}

export function createStorageBrowserMockPort(options: StorageBrowserMockOptions = {}): StorageBrowserPort {
  const scenario = options.scenario ?? "default";
  const schedule = options.schedule ?? ((run, delayMs) => { globalThis.setTimeout(run, delayMs); });
  const now = options.now ?? Date.now;
  const tree = mockTree();
  const singleHint: BrowserLayoutHint = { formats: [{ formatId: "delta", callability: "unsupported" }] };
  const ambiguousHint: BrowserLayoutHint = { formats: [
    { formatId: "delta", callability: "unsupported" }, { formatId: "iceberg", callability: "unsupported" },
  ] };
  const layouts: MockNode[] = options.layoutHints ? [
    node("_delta_log", "directory"),
    { ...node("layout-table", "directory", "plain", [node("_delta_log", "directory")]), layoutHint: singleHint },
    { ...node("layout-ambiguous", "directory", "plain", [node("_delta_log", "directory"), node("metadata", "directory")]), layoutHint: ambiguousHint },
    node("layout-without-hint", "directory", "plain", [file("notes.txt")]),
  ] : [];
  const copyTree: MockNode = { ...node("Copies", "directory", "plain", [
    ...tree.children.filter((item) => item.name !== "prisena-demo.parquet"),
    file("prisena-demo.parquet", 346_300),
    file("copy-fails.parquet", 346_300),
    file("too-large.parquet", BROWSER_MOCK_COPY_LIMIT_BYTES + 1),
    ...layouts,
  ]), ...(options.layoutHints ? { layoutHint: singleHint } : {}) };
  const hdfsTree = node("HDFS", "directory", "plain", [
    ...tree.children.filter((item) => ["archive", "large", "limited", "locked"].includes(item.name)),
    file("订单.parquet"), file("Alpha.parquet"), file("notes.txt"),
  ]);
  const nodes = new Map<number, MockNode>();
  const index = (current: MockNode) => {
    nodes.set(current.id, current);
    current.children.forEach(index);
  };
  index(tree);
  index(copyTree);
  index(hdfsTree);
  const listeners = new Set<(payload: unknown) => void>();
  const leases = new Map<string, MockLease>();
  let nextLease = 1;
  let rootActivated = scenario !== "notActivated" && scenario !== "rebinding";
  let resetSent = false;
  const outbox: { payload: string; delayMs: number }[] = [];
  let pumping = false;
  let highWater = 0;
  const receipts = new Map<number, { key: string; receipt: BrowserCommandReceipt }>();

  /* ------------------------------------------------------------ delivery */

  const pump = () => {
    const next = outbox.shift();
    if (!next) {
      pumping = false;
      return;
    }
    schedule(() => {
      for (const listener of [...listeners]) listener(next.payload);
      pump();
    }, next.delayMs);
  };

  const send = (payload: string, delayMs: number) => {
    outbox.push({ payload, delayMs });
    if (!pumping) {
      pumping = true;
      pump();
    }
  };

  const encode = (lease: MockLease, body: BrowserEventBody, sequence: number): string => JSON.stringify({
    lease: lease.id, epoch: lease.epoch, sequence, body,
  } satisfies BrowserEvent);

  /** Send one event at the lease's next sequence; boundaries are what an ACK may name. */
  const emit = (lease: MockLease, body: BrowserEventBody, delayMs = 90, boundary = true) => {
    lease.sequence += 1;
    if (boundary) lease.boundaries.add(lease.sequence);
    send(encode(lease, body, lease.sequence), delayMs);
  };

  /* -------------------------------------------------------------- views */

  const displayId = (item: MockNode): BrowserDisplayId => `n${item.id}`;
  const bindingEpoch = (item: MockNode) => 1_000 + item.id;

  const entryOf = (directory: MockNode, item: MockNode, hdfs = false): BrowserEntry => ({
    displayId: displayId(item),
    ...(hdfs || comparatorOf(directory) === "noGlobalOrder" ? {} : { projectionAnchor: `k${item.id}` }),
    name: { display: item.name, rawHex: hex(item.name) },
    facet: "name",
    kind: item.kind,
    observationGeneration: 1,
    ...(item.kind === "directory" ? { directoryBindingEpoch: bindingEpoch(item) } : {}),
    ...(item.size !== undefined ? { size: item.size } : {}),
    ...(item.kind === "file" ? { modified: { unixSeconds: MOCK_MTIME + item.id * 60, nanoseconds: 0, precision: "seconds" } } : {}),
    recognition: item.formatId && !hdfs
      ? { kind: "candidates", candidates: [{ formatId: item.formatId, callability: "supported" }] }
      : { kind: "notTarget" },
  });

  const retained = (lease: MockLease) => sourceOrder(lease.node, lease.hdfs).slice(lease.start, lease.end);

  const coverageOf = (lease: MockLease): BrowserCoverage => {
    const total = lease.node.children.length;
    const base = {
      scope: { kind: "queriedDirectory" as const },
      observedEntries: lease.end,
      unrepresentableEntries: 0,
      clientSkippedEntries: 0,
    };
    switch (lease.node.behavior) {
      case "limited":
        return {
          ...base,
          traversal: { kind: "partial", reason: "entries", restartRequired: true },
          progress: { kind: "coverageLimited", reason: "directoryCapacity", policyEpoch: 1, capabilityEpoch: 1 },
        };
      case "server":
        return {
          ...base,
          unrepresentableEntries: 1,
          serverSkippedEntries: 2,
          traversal: { kind: "completedTraversal", basis: { kind: "serverReported" } },
          progress: { kind: "available" },
        };
      default:
        return {
          ...base,
          // A filled window settles its operation as Partial; the next page
          // continues it without a restart (complete design §6.1). An FTPS
          // listing is never more than what the server reported.
          traversal: lease.end === 0 && total > 0
            ? { kind: "notStarted" }
            : lease.end < total
              ? { kind: "partial", reason: "entries", restartRequired: false }
              : lease.ftps || lease.sftp || lease.hdfs
                ? { kind: "completedTraversal", basis: { kind: "serverReported" } }
                : { kind: "completedTraversal", basis: { kind: "qualified", profile: "browser-mock", scope: { kind: "queriedDirectory" } } },
          progress: { kind: "available" },
        };
    }
  };

  const statusOf = (lease: MockLease): BrowserViewStatus => {
    const total = lease.node.children.length;
    const unordered = lease.node.behavior === "unordered";
    const invalidating = lease.root.kind !== "active" && lease.root.kind !== "paused"
      || lease.root.kind === "paused" && (lease.root.issue.code === "revoked" || lease.root.issue.code === "trustChanged")
      || lease.freshness.kind === "paused" && (lease.freshness.issue.code === "revoked" || lease.freshness.issue.code === "trustChanged");
    return {
      root: lease.root,
      ...((lease.ftps || lease.sftp) && lease.end > 0 && !invalidating && lease.node.layoutHint
        ? { layoutHint: lease.node.layoutHint } : {}),
      coverage: coverageOf(lease),
      freshness: {
        state: lease.freshness,
        lastCalibration: { scope: { kind: "queriedDirectory" }, startedAtUnixMs: lease.calibratedAt - 140, finishedAtUnixMs: lease.calibratedAt },
        leaseAcquisition: lease.ftps || lease.sftp || lease.hdfs ? "freshPerOperation" : "noCredential",
        // HD-7 candidate presentation only; this schedules no real timer.
        calibrationMode: "budgetedWhileActivated",
      },
      navigation: {
        mode: "residentWindow",
        relocation: lease.hdfs ? "restartTraversal" : unordered ? "retainedOnly" : "sourceKeySeek",
        comparator: lease.hdfs ? "javaSignedBytes" : comparatorOf(lease.node),
        capabilityEpoch: 1,
        qualification: { client: "supported", server: "supported", configuration: "supported", application: "notQualified" },
        ...(lease.end > 0 && lease.end < total && lease.node.behavior !== "limited"
          ? { next: `c${lease.id.slice(6)}-${lease.end}` } : {}),
        ...(lease.start > 0 && !lease.hdfs ? { anchor: `a${lease.id.slice(6)}-${lease.start}` } : {}),
      },
    };
  };

  const snapshot = (lease: MockLease, delayMs = 120) => {
    if (lease.node.behavior === "unordered") return segmentedSnapshot(lease, delayMs);
    emit(lease, {
      kind: "snapshot",
      snapshot: { kind: "complete", window: { entries: retained(lease).map((item) => entryOf(lease.node, item, lease.hdfs)), status: statusOf(lease) } },
    }, delayMs);
  };

  /** Begin, ordered chunks with their exact encoded total, End — shown only once End validates. */
  const segmentedSnapshot = (lease: MockLease, delayMs: number) => {
    const rows = retained(lease).map((item) => entryOf(lease.node, item, lease.hdfs));
    const chunkRows = 10;
    const chunks = Math.max(1, Math.ceil(rows.length / chunkRows));
    const snapshotId = `s${lease.id.slice(6)}e${lease.epoch}q${lease.sequence + 1}`;
    const beginSequence = lease.sequence + 1;
    const encoded = Array.from({ length: chunks }, (_, ordinal) => encode(lease, {
      kind: "snapshot",
      snapshot: { kind: "chunk", snapshotId, ordinal, entries: rows.slice(ordinal * chunkRows, (ordinal + 1) * chunkRows) },
    }, beginSequence + 1 + ordinal));
    emit(lease, {
      kind: "snapshot",
      snapshot: {
        kind: "begin",
        snapshotId,
        totalRows: rows.length,
        totalEncodedBytes: encoded.reduce((sum, text) => sum + utf8ByteLength(text), 0),
        chunks,
        status: statusOf(lease),
      },
    }, delayMs, false);
    for (const text of encoded) {
      lease.sequence += 1;
      send(text, 260);
    }
    emit(lease, { kind: "snapshot", snapshot: { kind: "end", snapshotId } }, 260);
  };

  const statusEvent = (lease: MockLease, delayMs = 90) => {
    emit(lease, {
      kind: "status",
      status: { committedView: { epoch: lease.epoch, sequence: lastCommit(lease) }, state: statusOf(lease) },
    }, delayMs);
  };

  /** The mock commits on every boundary except a Status; the last commit is the latest non-status boundary. */
  const commits = new Map<string, number>();
  const lastCommit = (lease: MockLease) => commits.get(lease.id) ?? 0;
  const committed = (lease: MockLease) => commits.set(lease.id, lease.sequence);

  const commitSnapshot = (lease: MockLease, delayMs?: number) => {
    rememberBrowserStorageView(lease.rootId, { lease: lease.id, epoch: lease.epoch }, retained(lease).map((item) => entryOf(lease.node, item, lease.hdfs)));
    snapshot(lease, delayMs);
    committed(lease);
  };

  /** Make the window [start, end) current with one Patch on the exact last sent base. */
  const patchWindow = (lease: MockLease, start: number, end: number, extra: BrowserRemoval[] = []) => {
    const before = new Set(retained(lease).map(displayId));
    const order = sourceOrder(lease.node, lease.hdfs);
    lease.start = start;
    lease.end = end;
    const after = order.slice(start, end);
    rememberBrowserStorageView(lease.rootId, { lease: lease.id, epoch: lease.epoch }, after.map((item) => entryOf(lease.node, item, lease.hdfs)));
    const afterIds = new Set(after.map(displayId));
    const removals: BrowserRemoval[] = [...before].filter((id) => !afterIds.has(id))
      .map((id) => ({ displayId: id, reason: "windowEvicted" as const }));
    emit(lease, {
      kind: "patch",
      patch: {
        baseSequence: lease.sequence,
        upserts: after.filter((item) => !before.has(displayId(item))).map((item) => entryOf(lease.node, item, lease.hdfs)),
        removals: [...removals, ...extra],
        order: after.map(displayId),
        status: statusOf(lease),
      },
    });
    committed(lease);
  };

  /* ---------------------------------------------------------- behaviors */

  const rootState = (): BrowserRootState => {
    if (scenario === "paused") {
      return { kind: "paused", issue: { code: "credentialUnavailable", recovery: "awaitCredentialAvailability", message: "The credential vault is locked." } };
    }
    if (scenario === "notActivated" && !rootActivated) return { kind: "notActivated" };
    if (scenario === "rebinding" && !rootActivated) return { kind: "rebinding", phase: "awaitingActivation" };
    return { kind: "active" };
  };

  /** The certificate review an untrusted FTPS Root pauses on, as natively. */
  const certificateReview: BrowserFreshnessState = {
    kind: "paused",
    issue: { code: "trustChanged", recovery: "awaitTrustRepair", message: "TrustChanged" },
  };

  const open = (item: MockNode, rootId: string, ftps = false, sftp = false, trusted = true, hdfs = false): MockLease => {
    const lease: MockLease = {
      id: `lease-${nextLease++}`,
      node: item,
      epoch: 1,
      sequence: 0,
      start: 0,
      end: 0,
      boundaries: new Set(),
      acknowledged: 0,
      root: rootState(),
      freshness: { kind: "observed" },
      calibratedAt: now(),
      liveAdded: 0,
      ftps,
      sftp,
      hdfs,
      rootId,
    };
    leases.set(lease.id, lease);
    const first = item.behavior === "large" ? 50 : item.children.length;
    lease.end = Math.min(item.children.length, first);
    if ((ftps || sftp) && !trusted) {
      // Nothing is listed before the certificate is confirmed in Connections.
      lease.freshness = certificateReview;
      lease.end = 0;
      emit(lease, { kind: "status", status: { state: statusOf(lease) } });
      return lease;
    }
    if ((item === tree || item === copyTree || item === hdfsTree) && scenario === "notActivated" && !rootActivated) {
      lease.freshness = { kind: "unobserved" };
      lease.end = 0;
      emit(lease, { kind: "status", status: { state: statusOf(lease) } });
      return lease;
    }
    if (item.behavior === "locked") {
      lease.freshness = { kind: "paused", issue: { code: "credentialUnavailable", recovery: "awaitCredentialAvailability", message: "The credential vault is locked." } };
    }
    if (item.behavior === "live") lease.freshness = { kind: "catchingUp" };
    commitSnapshot(lease);
    if (item.behavior === "live") scheduleLive(lease);
    if ((item === tree || item === copyTree || item === hdfsTree) && scenario === "reset" && !resetSent) {
      resetSent = true;
      emit(lease, { kind: "resetRequired", reset: { resetId: "mock-reset-1", reason: "slowConsumer" } }, 900, false);
    }
    return lease;
  };

  /** A directory that keeps changing for a while: a few new files, then caught up. */
  const scheduleLive = (lease: MockLease) => {
    schedule(() => {
      if (!leases.has(lease.id) || lease.node.children.length >= MOCK_LIVE_LIMIT) return;
      lease.liveAdded += 1;
      lease.node.children.push(file(`ingest-${String(lease.node.children.length + 1).padStart(3, "0")}.parquet`));
      const done = lease.liveAdded >= 4;
      lease.freshness = done ? { kind: "observed" } : { kind: "catchingUp" };
      lease.calibratedAt = now();
      patchWindow(lease, 0, lease.node.children.length);
      if (!done) scheduleLive(lease);
    }, 1_500);
  };

  const activateRoot = () => {
    if (rootActivated) return;
    rootActivated = true;
    for (const lease of leases.values()) {
      if (scenario === "rebinding") {
        lease.root = { kind: "rebinding", phase: "authorizing" };
        statusEvent(lease, 60);
        lease.root = { kind: "active" };
        lease.calibratedAt = now();
        patchWindow(lease, lease.start, lease.end);
      } else {
        lease.root = { kind: "active" };
        lease.freshness = { kind: "observed" };
        lease.calibratedAt = now();
        lease.end = Math.min(lease.node.children.length, lease.node.behavior === "large" ? 50 : lease.node.children.length);
        commitSnapshot(lease);
      }
    }
  };

  /* ------------------------------------------------------------ commands */

  const refuse = (refusal: BrowserCommandRefusal): BrowserReceiptOutcome => ({ kind: "refused", refusal });

  /** Native's request-sequence ledger, in miniature: replay, conflict, expiry, order. */
  const ledger = (request: { readonly requestSequence: number }, kind: string, run: () => BrowserReceiptOutcome) => {
    const key = `${kind}:${JSON.stringify(request)}`;
    const sequence = request.requestSequence;
    let receipt: BrowserCommandReceipt;
    if (sequence <= highWater) {
      const retained = receipts.get(sequence);
      receipt = retained === undefined
        ? { kind: "sequenced", requestSequence: sequence, outcome: refuse({ kind: "retryWindowExpired" }) }
        : retained.key === key ? retained.receipt
          : { kind: "sequenced", requestSequence: sequence, outcome: refuse({ kind: "payloadConflict" }) };
    } else if (sequence !== highWater + 1) {
      receipt = { kind: "sequenced", requestSequence: sequence, outcome: refuse({ kind: "sequenceOutOfOrder", expectedSequence: highWater + 1 }) };
    } else {
      highWater = sequence;
      receipt = { kind: "sequenced", requestSequence: sequence, outcome: run() };
      receipts.set(sequence, { key, receipt });
      if (receipts.size > MOCK_RECEIPTS) receipts.delete(receipts.keys().next().value!);
    }
    return Promise.resolve(JSON.parse(JSON.stringify(receipt)) as unknown);
  };

  const leaseFor = (view: { readonly lease: string; readonly epoch: number }) => {
    const lease = leases.get(view.lease);
    if (!lease) return refuse({ kind: "unknownLease" });
    if (view.epoch !== lease.epoch) return refuse({ kind: "staleViewEpoch" });
    return lease;
  };

  const observe = (request: BrowserObserveRequest): BrowserReceiptOutcome => {
    if (request.activation === "activateForBrowsing") activateRoot();
    if (request.existing) {
      const lease = leaseFor(request.existing);
      if (!("id" in lease)) return lease;
      if (request.freshness === "explicitRetry") {
        if ((lease.ftps && browserFtpsRootTrusted(request.root) === false)
          || (lease.sftp && browserSftpRootTrusted(request.root) === false)) {
          lease.freshness = certificateReview;
          statusEvent(lease, 120);
          return { kind: "observed", view: { lease: lease.id, epoch: lease.epoch } };
        }
        if ((lease.ftps || lease.sftp) && lease.end === 0) {
          lease.freshness = { kind: "observed" };
          lease.end = Math.min(lease.node.children.length, lease.node.behavior === "large" ? 50 : lease.node.children.length);
        }
        lease.calibratedAt = now();
        commitSnapshot(lease, 160);
      }
      return { kind: "observed", view: { lease: lease.id, epoch: lease.epoch } };
    }
    if (request.directory.kind === "root") {
      const ftpsTrusted = browserFtpsRootTrusted(request.root);
      const sftpTrusted = browserSftpRootTrusted(request.root);
      const remoteCopy = ftpsTrusted !== null || sftpTrusted !== null;
      const hdfs = browserHdfsRoot(request.root);
      const lease = open(hdfs ? hdfsTree : remoteCopy ? copyTree : tree, request.root, ftpsTrusted !== null, sftpTrusted !== null,
        ftpsTrusted !== false && sftpTrusted !== false, hdfs);
      return { kind: "observed", view: { lease: lease.id, epoch: lease.epoch } };
    }
    if (request.directory.kind !== "entry") return refuse({ kind: "invalidRequest" });
    const parent = leaseFor(request.directory.view);
    if (!("id" in parent)) return parent;
    const id = Number(request.directory.displayId.slice(1));
    const child = parent.node.children.find((item) => item.id === id);
    if (!child || child.kind !== "directory") return refuse({ kind: "invalidRequest" });
    if (request.directory.directoryBindingEpoch !== bindingEpoch(child)) return refuse({ kind: "staleDirectoryBinding" });
    const lease = open(child, parent.rootId, parent.ftps, parent.sftp, true, parent.hdfs);
    return { kind: "observed", view: { lease: lease.id, epoch: lease.epoch } };
  };

  const advance = (request: BrowserAdvanceRequest): BrowserReceiptOutcome => {
    const lease = leaseFor(request.view);
    if (!("id" in lease)) return lease;
    const total = lease.node.children.length;
    const step = 50;
    if (request.intent.kind === "next") {
      if (request.intent.cursor !== statusOf(lease).navigation.next) return refuse({ kind: "invalidCursor" });
      const end = Math.min(total, lease.end + step);
      patchWindow(lease, Math.max(lease.start, end - MOCK_WINDOW_LIMIT), end);
    } else {
      if (request.intent.anchor !== statusOf(lease).navigation.anchor) {
        return refuse({ kind: "anchorEvicted", relocation: statusOf(lease).navigation.relocation });
      }
      const start = Math.max(0, lease.start - step);
      patchWindow(lease, start, Math.min(lease.end, start + MOCK_WINDOW_LIMIT));
    }
    return { kind: "advanced", view: { lease: lease.id, epoch: lease.epoch } };
  };

  const release = (request: BrowserReleaseRequest): BrowserReceiptOutcome => {
    forgetBrowserStorageView(request.view.lease);
    leases.delete(request.view.lease);
    commits.delete(request.view.lease);
    return { kind: "released" };
  };

  const acknowledge = (request: BrowserAckRequest): BrowserReceiptOutcome => {
    const lease = leaseFor(request.view);
    if (!("id" in lease)) return lease;
    if (request.sequence > lease.sequence) return refuse({ kind: "ackBeyondLastSent" });
    if (request.sequence > lease.acknowledged && !lease.boundaries.has(request.sequence)) {
      return refuse({ kind: "snapshotIncomplete" });
    }
    lease.acknowledged = Math.max(lease.acknowledged, request.sequence);
    for (const boundary of [...lease.boundaries]) if (boundary <= lease.acknowledged) lease.boundaries.delete(boundary);
    return { kind: "acknowledged", view: { lease: lease.id, epoch: lease.epoch }, sequence: request.sequence };
  };

  const reset = (request: BrowserResetRequest): BrowserReceiptOutcome => {
    const lease = leaseFor(request.view);
    if (!("id" in lease)) return lease;
    // A reset replaces the window under a new epoch; the listing itself goes on.
    lease.epoch += 1;
    lease.sequence = 0;
    lease.boundaries = new Set();
    lease.acknowledged = 0;
    commitSnapshot(lease, 180);
    return { kind: "resetAccepted", view: { lease: lease.id, epoch: lease.epoch } };
  };

  return {
    observe: (request) => ledger(request, "observe", () => observe(request)),
    advance: (request) => ledger(request, "advance", () => advance(request)),
    release: (request) => ledger(request, "release", () => release(request)),
    acknowledge: (request) => ledger(request, "acknowledge", () => acknowledge(request)),
    reset: (request) => ledger(request, "reset", () => reset(request)),
    subscribe: (listener) => {
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
  };
}

let previewPort: StorageBrowserPort | null | undefined;

/**
 * The Browser Mock's port when the page asks for the Storage Browser preview
 * (`?storageBrowser=mock`), else `null`. Never in Tauri, never in a build:
 * native keeps its current Workspace Root path until WP7 switches it.
 */
export function storageBrowserPreviewPort(): StorageBrowserPort | null {
  // A build defines the development realm away, and this whole path with it.
  if (!BROWSER_MOCK_RECORDINGS_SERVED) return null;
  if (previewPort !== undefined) return previewPort;
  const search = typeof window === "undefined" ? "" : window.location?.search ?? "";
  const parameters = new URLSearchParams(search);
  const scenario = parameters.get("storageBrowserScenario");
  previewPort = !isTauri() && parameters.get("storageBrowser") === "mock"
    ? createStorageBrowserMockPort({
        scenario: scenario === "rebinding" || scenario === "notActivated" || scenario === "paused" || scenario === "reset" || scenario === "openCopy"
          ? scenario
          : "default",
        layoutHints: parameters.get("layoutHints") === "1",
      })
    : null;
  return previewPort;
}
