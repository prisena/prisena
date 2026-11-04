import type {
  BucketCandidate,
  ConnectionAvailability,
  ConnectionProjection,
  ConnectionRegistryRuntime,
  ConnectionRegistrySnapshot,
  MountedRootProjection,
} from "../../api";
import type { FtpsMountedRootCheckOutcome, HdfsConnectionCheckResponse, HdfsMountedRootCheckResponse, SftpMountedRootCheckOutcome } from "../../api/types";
import { ftpsCheckAwaitsCertificateReview, ftpsTrustBlocksConnections, ftpsTrustState } from "./ftpsTrust";
import { sftpTrustBlocksConnections, sftpTrustState } from "./sftpTrust";

/**
 * Where the Connections sidebar is, what it is waiting on, and what it last
 * heard back.
 *
 * This is the same seam the workspace has in `src/workbench`: one state shape
 * with a pure reducer, so that "start an operation", "an operation failed",
 * and "the registry changed underneath us" are named transitions rather than
 * eight `set*` calls that each caller has to remember to make in the right
 * order. Every operation in this sidebar clears the failure, clears the
 * notice, and marks itself busy; when that was open-coded, the one path that
 * forgot a step looked exactly like the paths that did not.
 *
 * Form drafts deliberately stay out. A half-typed bucket name is local to the
 * form holding it and has no meaning to anything here.
 */
export type ConnectionsRoute =
  | { kind: "list" }
  | { kind: "settings" }
  | { kind: "reset" }
  | { kind: "detail"; connectionId: string }
  | { kind: "create" }
  | { kind: "rename"; connectionId: string }
  | { kind: "access"; connectionId: string }
  | { kind: "mount"; connectionId: string; mountId?: string }
  | { kind: "delete"; connectionId: string }
  | { kind: "forget"; connectionId: string; mountId: string };

export type DiscoveryState =
  | { kind: "idle" }
  | {
      kind: "loading";
      taskId: string;
      connectionId: string;
      connectionRevision: string;
      buckets: BucketCandidate[];
      nextCursor?: string;
    }
  | {
      kind: "available";
      taskId: string;
      connectionId: string;
      connectionRevision: string;
      buckets: BucketCandidate[];
      nextCursor?: string;
    }
  | { kind: "failed"; message: string };

export interface ConnectionCheckRecord {
  revision: string;
  availability: ConnectionAvailability;
  hdfs?: HdfsConnectionCheckResponse;
}

/**
 * One SFTP Mounted Root Check (WP10b), with the Revision and host-key trust
 * epoch its Binding used and the literal path it examined: it describes
 * nothing once any of them has changed.
 */
export interface SftpRootCheckRecord {
  connectionRevision: string;
  trustEpoch: number;
  absolutePath: string;
  outcome: SftpMountedRootCheckOutcome;
}

/**
 * One FTPS Mounted Root Check (WP11b), with the Revision and certificate
 * trust epoch its Binding used and the literal path it examined: it
 * describes nothing once any of them has changed.
 */
export interface FtpsRootCheckRecord {
  connectionRevision: string;
  trustEpoch: number;
  absolutePath: string;
  outcome: FtpsMountedRootCheckOutcome;
}

/** The complete historical native reply, retained only for its exact Mount. */
export type HdfsRootCheckRecord = HdfsMountedRootCheckResponse;

export interface ConnectionsState {
  runtime: ConnectionRegistryRuntime | null;
  route: ConnectionsRoute;
  /** The in-flight operation's id, or `null`. One at a time, by design. */
  busy: string | null;
  /**
   * The task that set `busy`, when it named one: a task the user navigated
   * away from releases the sidebar only while it is still this owner.
   */
  busyOwner: string | null;
  notice: string | null;
  failure: string | null;
  /** Reachability last observed per connection, keyed by connection id. */
  checks: Record<string, ConnectionCheckRecord>;
  /** Reachability last observed per mounted root, keyed by mount id. */
  rootChecks: Record<string, string>;
  /** SFTP Mounted Root Checks, keyed by mount id. */
  sftpRootChecks: Record<string, SftpRootCheckRecord>;
  /** FTPS Mounted Root Checks, keyed by mount id. */
  ftpsRootChecks: Record<string, FtpsRootCheckRecord>;
  hdfsRootChecks: Record<string, HdfsRootCheckRecord>;
  /** Registry revision seen before each Check began; not a native access token. */
  hdfsRootCheckRevisions: Record<string, number>;
  /** Highest actual ConnectionRegistryChanged event, independent of refreshes. */
  hdfsRegistryBarrier: number;
  discovery: DiscoveryState;
}

export const initialConnectionsState: ConnectionsState = {
  runtime: null,
  route: { kind: "list" },
  busy: null,
  busyOwner: null,
  notice: null,
  failure: null,
  checks: {},
  rootChecks: {},
  sftpRootChecks: {},
  ftpsRootChecks: {},
  hdfsRootChecks: {},
  hdfsRootCheckRevisions: {},
  hdfsRegistryBarrier: 0,
  discovery: { kind: "idle" },
};

export type ConnectionsAction =
  | { type: "credentials/changed"; invalidateChecks?: boolean }
  /** A route change. Abandons any reading that belonged to the old route. */
  | { type: "route/go"; route: ConnectionsRoute }
  | { type: "operation/started"; operation: string; keepNotice?: boolean; owner?: string }
  | { type: "operation/finished" }
  /**
   * A task the user navigated away from settled: it releases the sidebar
   * only if it still holds it, never another task's operation — not even a
   * newer task with the same operation id (WP10b review).
   */
  | { type: "operation/abandoned"; owner: string }
  | { type: "operation/failed"; message: string }
  | { type: "notice/shown"; message: string }
  | { type: "registry/loaded"; runtime: ConnectionRegistryRuntime }
  | { type: "registry/changed"; documentRevision: number }
  | { type: "registry/unavailable"; message: string }
  /** A registry the sidebar itself replaced: import, reset, mutation. */
  | { type: "registry/replaced"; registry: ConnectionRegistrySnapshot; route: ConnectionsRoute }
  | { type: "check/recorded"; connectionId: string; record: ConnectionCheckRecord }
  | { type: "root-check/recorded"; mountId: string; label: string }
  | { type: "sftp-root-check/recorded"; mountId: string; record: SftpRootCheckRecord }
  | { type: "ftps-root-check/recorded"; mountId: string; record: FtpsRootCheckRecord }
  | { type: "hdfs-root-check/recorded"; mountId: string; record: HdfsRootCheckRecord; registryRevision: number }
  | { type: "discovery/set"; discovery: DiscoveryState };

export function connectionsReducer(
  state: ConnectionsState,
  action: ConnectionsAction,
): ConnectionsState {
  switch (action.type) {
    case "route/go":
      return {
        ...state,
        route: action.route,
        // A reading belongs to the route that asked for it. Carrying a bucket
        // list or a failure into the next route attributes it to the wrong
        // connection.
        discovery: { kind: "idle" },
        failure: null,
        notice: null,
      };

    case "operation/started":
      return {
        ...state,
        busy: action.operation,
        busyOwner: action.owner ?? null,
        failure: null,
        // A check reports its result as a notice, so it keeps what is showing
        // until it has something to replace it with.
        notice: action.keepNotice ? state.notice : null,
      };

    case "operation/finished":
      return { ...state, busy: null, busyOwner: null };

    case "operation/abandoned":
      return state.busy !== null && state.busyOwner === action.owner
        ? { ...state, busy: null, busyOwner: null }
        : state;

    case "operation/failed":
      return { ...state, busy: null, busyOwner: null, failure: action.message };

    case "notice/shown":
      return { ...state, notice: action.message };

    case "credentials/changed":
      // An automatic unlock event can arrive after its own Check completes.
      if (action.invalidateChecks === false) return state;
      // An earlier successful check must not outlive a protection change.
      // Keep in-flight tasks and failures; only their old presentation expires.
      return { ...state, checks: {}, rootChecks: {}, sftpRootChecks: {}, ftpsRootChecks: {}, hdfsRootChecks: {}, hdfsRootCheckRevisions: {}, notice: null };

    case "registry/changed": {
      if (action.documentRevision <= state.hdfsRegistryBarrier) return state;
      // A -> B -> A can coalesce into one snapshot containing A. The actual
      // mutation event retires older observations even when no read saw B.
      // Late events cannot erase a Check started from an equal/newer snapshot.
      const hdfsRootChecks = Object.fromEntries(Object.entries(state.hdfsRootChecks)
        .filter(([id]) => (state.hdfsRootCheckRevisions[id] ?? 0) >= action.documentRevision));
      const hdfsRootCheckRevisions = Object.fromEntries(Object.entries(state.hdfsRootCheckRevisions)
        .filter(([id]) => id in hdfsRootChecks));
      return { ...state, hdfsRootChecks, hdfsRootCheckRevisions, hdfsRegistryBarrier: action.documentRevision };
    }

    case "registry/loaded": {
      const runtime = reconcile(state, action.runtime);
      const registry = runtime.status === "ready" ? runtime.registry : null;
      // Observing a changed Mount retires the old proof permanently: changing
      // A -> B -> A must not make the earlier A result reappear.
      const hdfsRootChecks = Object.fromEntries(Object.entries(state.hdfsRootChecks).filter(([id, record]) => {
        const mount = registry?.mountedRoots.find((root) => root.mountId === id);
        const connection = mount && registry?.connections.find((item) => item.connectionId === mount.connectionId);
        return mount && connection && currentHdfsRootCheck(record, connection, mount) !== null;
      }));
      const hdfsRootCheckRevisions = Object.fromEntries(Object.entries(state.hdfsRootCheckRevisions)
        .filter(([id]) => id in hdfsRootChecks));
      return { ...state, runtime, hdfsRootChecks, hdfsRootCheckRevisions, failure: null };
    }

    case "registry/unavailable":
      return { ...state, runtime: { status: "unavailable" }, failure: action.message };

    case "registry/replaced":
      // Everything observed about the old registry describes connections that
      // may no longer exist. Reachability is not carried across.
      return {
        ...state,
        runtime: { status: "ready", registry: action.registry },
        route: action.route,
        checks: {},
        rootChecks: {},
        sftpRootChecks: {},
        ftpsRootChecks: {},
        hdfsRootChecks: {},
        hdfsRootCheckRevisions: {},
        discovery: { kind: "idle" },
      };

    case "check/recorded":
      return {
        ...state,
        checks: { ...state.checks, [action.connectionId]: action.record },
      };

    case "root-check/recorded":
      return {
        ...state,
        rootChecks: { ...state.rootChecks, [action.mountId]: action.label },
      };

    case "sftp-root-check/recorded":
      return {
        ...state,
        sftpRootChecks: { ...state.sftpRootChecks, [action.mountId]: action.record },
      };

    case "ftps-root-check/recorded":
      return {
        ...state,
        ftpsRootChecks: { ...state.ftpsRootChecks, [action.mountId]: action.record },
      };

    case "hdfs-root-check/recorded":
      if (action.registryRevision < state.hdfsRegistryBarrier) return state;
      return {
        ...state,
        hdfsRootChecks: { ...state.hdfsRootChecks, [action.mountId]: action.record },
        hdfsRootCheckRevisions: { ...state.hdfsRootCheckRevisions, [action.mountId]: action.registryRevision },
      };

    case "discovery/set":
      return { ...state, discovery: action.discovery };
  }
}

/** Path edits keep the Connection Revision, so both identities and the path matter. */
export function currentHdfsRootCheck(
  record: HdfsRootCheckRecord | undefined,
  connection: ConnectionProjection,
  mountedRoot: MountedRootProjection,
): HdfsRootCheckRecord | null {
  if (!record || connection.access.protocol !== "hdfs" || mountedRoot.root.protocol !== "hdfs"
    || record.mountId !== mountedRoot.mountId || mountedRoot.connectionId !== connection.connectionId
    || record.connectionRevision !== connection.connectionRevision
    || record.absolutePath !== mountedRoot.root.config.absolutePath) return null;
  return record;
}

/**
 * The SFTP Mounted Root Check still describing this Mount: the same
 * Revision, host-key trust epoch and literal path (a Mount edit keeps the
 * Revision). A stop at the host key describes a review that is gone once it
 * was confirmed or dismissed. Anything older is not shown.
 */
export function currentSftpRootCheck(
  record: SftpRootCheckRecord | undefined,
  connection: ConnectionProjection,
  mountedRoot: MountedRootProjection,
): SftpRootCheckRecord | null {
  if (!record) return null;
  const epoch = connection.hostKeyTrust?.trustEpoch ?? 0;
  const path = mountedRoot.root.protocol === "sftp" ? mountedRoot.root.config.absolutePath : null;
  if (record.connectionRevision !== connection.connectionRevision
    || record.trustEpoch !== epoch
    || mountedRoot.connectionId !== connection.connectionId
    || record.absolutePath !== path) return null;
  if (record.outcome.kind === "refused" && record.outcome.issue.code === "trustChanged"
    && !sftpTrustBlocksConnections(sftpTrustState(connection))) return null;
  return record;
}

/**
 * The FTPS Mounted Root Check still describing this Mount: the same
 * Revision, certificate trust epoch and literal path (a Mount edit keeps the
 * Revision). A stop at the certificate describes a review that is gone once
 * it was confirmed or dismissed. Anything older is not shown.
 */
export function currentFtpsRootCheck(
  record: FtpsRootCheckRecord | undefined,
  connection: ConnectionProjection,
  mountedRoot: MountedRootProjection,
): FtpsRootCheckRecord | null {
  if (!record) return null;
  const trust = connection.access.protocol === "ftps"
    && connection.certificateTrust?.host === connection.access.config.host
    && connection.certificateTrust.port === connection.access.config.port
    ? connection.certificateTrust
    : undefined;
  const epoch = trust?.trustEpoch ?? 0;
  const path = mountedRoot.root.protocol === "ftps" ? mountedRoot.root.config.absolutePath : null;
  if (record.connectionRevision !== connection.connectionRevision
    || record.trustEpoch !== epoch
    || mountedRoot.connectionId !== connection.connectionId
    || record.absolutePath !== path) return null;
  // A stop at (or before) a certificate under review is retired once that
  // review is gone; a key that was not proven or an unusable certificate
  // left nothing to review and stays until the Binding changes.
  if (ftpsCheckAwaitsCertificateReview(record.outcome)
    && !ftpsTrustBlocksConnections(ftpsTrustState(connection))) return null;
  return record;
}

/**
 * Folds a freshly read registry into the current state.
 *
 * A refresh can arrive describing a registry older than the one already held —
 * the native layer pushes change notifications and the sidebar also polls, so
 * two reads race. Document revision decides, and the newer one wins.
 */
function reconcile(
  state: ConnectionsState,
  incoming: ConnectionRegistryRuntime,
): ConnectionRegistryRuntime {
  const current = state.runtime;
  if (current?.status !== "ready" || incoming.status !== "ready") return incoming;
  return current.registry.documentRevision > incoming.registry.documentRevision
    ? current
    : incoming;
}

/** The registry, or `null` while it is loading or unavailable. */
export function readyRegistry(
  state: ConnectionsState,
): ConnectionRegistrySnapshot | null {
  return state.runtime?.status === "ready" ? state.runtime.registry : null;
}

/** The connection the current route names, if it still exists. */
export function routedConnection(
  state: ConnectionsState,
): ConnectionProjection | null {
  const registry = readyRegistry(state);
  const route = state.route;
  if (!registry || !("connectionId" in route)) return null;
  return registry.connections.find(
    (item) => item.connectionId === route.connectionId,
  ) ?? null;
}

/**
 * The route to fall back to when the one in hand names something the registry
 * no longer has — a connection deleted in another window, a root forgotten.
 *
 * Returns `null` when the current route is still valid, so a caller can leave
 * state untouched rather than replacing it with an equal value.
 */
export function survivingRoute(
  route: ConnectionsRoute,
  registry: ConnectionRegistrySnapshot,
): ConnectionsRoute | null {
  const connections = new Set(registry.connections.map((item) => item.connectionId));
  const mounts = new Set(registry.mountedRoots.map((item) => item.mountId));

  if ("connectionId" in route && !connections.has(route.connectionId)) {
    return { kind: "list" };
  }
  if (route.kind === "mount" && route.mountId && !mounts.has(route.mountId)) {
    return { kind: "detail", connectionId: route.connectionId };
  }
  if (route.kind === "forget" && !mounts.has(route.mountId)) {
    return { kind: "detail", connectionId: route.connectionId };
  }
  return null;
}

/**
 * Whether an in-flight bucket discovery still describes the connection
 * revision it was started against. A revision bump means the credentials or
 * endpoint changed, so the buckets on screen are about a connection that no
 * longer exists in that form.
 */
export function discoveryOutlivedItsConnection(
  discovery: DiscoveryState,
  registry: ConnectionRegistrySnapshot,
): boolean {
  if (discovery.kind !== "loading" && discovery.kind !== "available") return false;
  const owner = registry.connections.find(
    (item) => item.connectionId === discovery.connectionId,
  );
  return owner?.connectionRevision !== discovery.connectionRevision;
}
