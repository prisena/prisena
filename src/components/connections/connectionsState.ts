import type {
  BucketCandidate,
  ConnectionAvailability,
  ConnectionProjection,
  ConnectionRegistryRuntime,
  ConnectionRegistrySnapshot,
} from "../../api";
import type { SftpMountedRootCheckOutcome } from "../../api/types";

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
}

/**
 * One SFTP Mounted Root Check (WP10b), with the Revision and host-key trust
 * epoch its Binding used: it describes nothing once either has changed.
 */
export interface SftpRootCheckRecord {
  connectionRevision: string;
  trustEpoch: number;
  outcome: SftpMountedRootCheckOutcome;
}

export interface ConnectionsState {
  runtime: ConnectionRegistryRuntime | null;
  route: ConnectionsRoute;
  /** The in-flight operation's id, or `null`. One at a time, by design. */
  busy: string | null;
  notice: string | null;
  failure: string | null;
  /** Reachability last observed per connection, keyed by connection id. */
  checks: Record<string, ConnectionCheckRecord>;
  /** Reachability last observed per mounted root, keyed by mount id. */
  rootChecks: Record<string, string>;
  /** SFTP Mounted Root Checks, keyed by mount id. */
  sftpRootChecks: Record<string, SftpRootCheckRecord>;
  discovery: DiscoveryState;
}

export const initialConnectionsState: ConnectionsState = {
  runtime: null,
  route: { kind: "list" },
  busy: null,
  notice: null,
  failure: null,
  checks: {},
  rootChecks: {},
  sftpRootChecks: {},
  discovery: { kind: "idle" },
};

export type ConnectionsAction =
  | { type: "credentials/changed"; invalidateChecks?: boolean }
  /** A route change. Abandons any reading that belonged to the old route. */
  | { type: "route/go"; route: ConnectionsRoute }
  | { type: "operation/started"; operation: string; keepNotice?: boolean }
  | { type: "operation/finished" }
  | { type: "operation/failed"; message: string }
  | { type: "notice/shown"; message: string }
  | { type: "registry/loaded"; runtime: ConnectionRegistryRuntime }
  | { type: "registry/unavailable"; message: string }
  /** A registry the sidebar itself replaced: import, reset, mutation. */
  | { type: "registry/replaced"; registry: ConnectionRegistrySnapshot; route: ConnectionsRoute }
  | { type: "check/recorded"; connectionId: string; record: ConnectionCheckRecord }
  | { type: "root-check/recorded"; mountId: string; label: string }
  | { type: "sftp-root-check/recorded"; mountId: string; record: SftpRootCheckRecord }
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
        failure: null,
        // A check reports its result as a notice, so it keeps what is showing
        // until it has something to replace it with.
        notice: action.keepNotice ? state.notice : null,
      };

    case "operation/finished":
      return { ...state, busy: null };

    case "operation/failed":
      return { ...state, busy: null, failure: action.message };

    case "notice/shown":
      return { ...state, notice: action.message };

    case "credentials/changed":
      // An automatic unlock event can arrive after its own Check completes.
      if (action.invalidateChecks === false) return state;
      // An earlier successful check must not outlive a protection change.
      // Keep in-flight tasks and failures; only their old presentation expires.
      return { ...state, checks: {}, rootChecks: {}, sftpRootChecks: {}, notice: null };

    case "registry/loaded":
      return { ...state, runtime: reconcile(state, action.runtime), failure: null };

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

    case "discovery/set":
      return { ...state, discovery: action.discovery };
  }
}

/**
 * The SFTP Mounted Root Check still describing this Connection: the same
 * Revision and host-key trust epoch. An older check is not shown.
 */
export function currentSftpRootCheck(
  record: SftpRootCheckRecord | undefined,
  connection: ConnectionProjection,
): SftpRootCheckRecord | null {
  if (!record) return null;
  const epoch = connection.hostKeyTrust?.trustEpoch ?? 0;
  return record.connectionRevision === connection.connectionRevision && record.trustEpoch === epoch
    ? record
    : null;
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
