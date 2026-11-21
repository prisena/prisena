import type {
  ConnectionRegistryRuntime,
  ConnectionRegistrySnapshot,
} from "../../generated/wire/types";
import type { MessageKey } from "../../i18n";

export type ConnectionsRoute =
  | { kind: "list" }
  | { kind: "create" }
  | { kind: "portable" }
  | { kind: "detail" | "access" | "delete"; connectionId: string }
  | { kind: "mount"; connectionId: string; mountId?: string }
  | { kind: "forget"; connectionId: string; mountId: string };

export interface ConnectionsState {
  runtime: ConnectionRegistryRuntime | null;
  route: ConnectionsRoute;
  busy: boolean;
  failure: MessageKey | null;
  notice: MessageKey | null;
}

export const initialConnectionsState: ConnectionsState = {
  runtime: null,
  route: { kind: "list" },
  busy: false,
  failure: null,
  notice: null,
};

type ConnectionsAction =
  | { type: "route/go"; route: ConnectionsRoute }
  | { type: "registry/loaded"; runtime: ConnectionRegistryRuntime }
  | { type: "operation/started" }
  | { type: "operation/settled"; failure: MessageKey | null; notice?: MessageKey }
  | { type: "operation/finished"; registry: ConnectionRegistrySnapshot; route: ConnectionsRoute };

export function connectionsReducer(state: ConnectionsState, action: ConnectionsAction): ConnectionsState {
  switch (action.type) {
    case "route/go": return { ...state, route: action.route, failure: null, notice: null };
    case "registry/loaded": return adopt(state, action.runtime, state.route);
    case "operation/started": return { ...state, busy: true, failure: null, notice: null };
    case "operation/settled": return { ...state, busy: false, failure: action.failure, notice: action.notice ?? null };
    case "operation/finished": return adopt(
      { ...state, busy: false, failure: null, notice: null },
      { kind: "ready", registry: action.registry },
      action.route,
    );
  }
}

function adopt(state: ConnectionsState, runtime: ConnectionRegistryRuntime, route: ConnectionsRoute): ConnectionsState {
  const current = state.runtime;
  if (current?.kind === "ready" && runtime.kind === "ready"
    && current.registry.documentRevision > runtime.registry.documentRevision) {
    runtime = current;
  }
  return { ...state, runtime, route: survivingRoute(runtime, route) };
}

function survivingRoute(runtime: ConnectionRegistryRuntime, route: ConnectionsRoute): ConnectionsRoute {
  if (runtime.kind !== "ready") return { kind: "list" };
  const { registry } = runtime;
  if ("connectionId" in route && !registry.connections.some((item) => item.connectionId === route.connectionId)) {
    return { kind: "list" };
  }
  if ("mountId" in route && route.mountId !== undefined
    && !registry.mountedRoots.some((item) => item.mountId === route.mountId && item.connectionId === route.connectionId)) {
    return { kind: "detail", connectionId: route.connectionId };
  }
  return route;
}
