import { describe, expect, test } from "bun:test";
import type {
  ConnectionProjection,
  ConnectionRegistrySnapshot,
  MountedRootProjection,
} from "../src/api";
import {
  connectionsReducer,
  discoveryOutlivedItsConnection,
  initialConnectionsState,
  readyRegistry,
  routedConnection,
  survivingRoute,
  type ConnectionsState,
  type DiscoveryState,
} from "../src/components/connections/connectionsState";

function connection(
  connectionId: string,
  connectionRevision = "rev-1",
): ConnectionProjection {
  return {
    connectionId,
    connectionRevision,
    displayName: connectionId,
    presentationOrder: 0,
    access: { protocol: "s3", config: {
      endpoint: { kind: "awsRegional", region: "us-east-1" },
      addressing: "virtualHostedStyle", transport: "httpsSystemTrust",
    } },
    credentialBindingId: `${connectionId}-binding`,
    credentialSource: { kind: "vaultStatic" },
    availability: "unchecked",
  };
}

function mount(mountId: string, connectionId: string): MountedRootProjection {
  return {
    mountId,
    connectionId,
    displayName: mountId,
    root: { protocol: "s3", config: {
      bucket: "bucket", prefix: "", regionBinding: { kind: "connectionDefault" },
    } },
  };
}

function snapshot(
  connections: ConnectionProjection[],
  mountedRoots: MountedRootProjection[] = [],
  documentRevision = 1,
): ConnectionRegistrySnapshot {
  return {
    documentRevision,
    connections,
    mountedRoots,
    connectionDeletionTombstoneCount: 0,
    credentialCleanupTombstoneCount: 0,
  };
}

/** A bucket listing that belongs to connection `c1` at `rev-1`. */
const listing: DiscoveryState = {
  kind: "available",
  taskId: "t1",
  connectionId: "c1",
  connectionRevision: "rev-1",
  buckets: [],
};

function ready(registry: ConnectionRegistrySnapshot): ConnectionsState {
  return connectionsReducer(initialConnectionsState, {
    type: "registry/loaded",
    runtime: { status: "ready", registry },
  });
}

describe("connections reducer", () => {
  test("starting an operation clears the previous failure so it cannot be read as this one's", () => {
    const failed = connectionsReducer(initialConnectionsState, {
      type: "operation/failed",
      message: "Keychain is locked",
    });
    expect(failed.failure).toBe("Keychain is locked");
    expect(failed.busy).toBeNull();

    const started = connectionsReducer(failed, {
      type: "operation/started",
      operation: "check:c1",
    });
    expect(started.failure).toBeNull();
    expect(started.busy).toBe("check:c1");
  });

  test("an operation that reports through a notice keeps the one already showing", () => {
    const noticed = connectionsReducer(initialConnectionsState, {
      type: "notice/shown",
      message: "Saved",
    });

    expect(connectionsReducer(noticed, {
      type: "operation/started",
      operation: "mutation:createConnection",
    }).notice).toBeNull();
    expect(connectionsReducer(noticed, {
      type: "operation/started",
      operation: "check:c1",
      keepNotice: true,
    }).notice).toBe("Saved");
  });

  test("an abandoned task releases only the busy state it set itself (WP10b review F1)", () => {
    const first = connectionsReducer(initialConnectionsState, {
      type: "operation/started", operation: "root-check:m1", owner: "task.1",
    });
    expect([first.busy, first.busyOwner]).toEqual(["root-check:m1", "task.1"]);
    // Navigating away leaves the sidebar busy until the task settles.
    const moved = connectionsReducer(first, { type: "route/go", route: { kind: "list" } });
    expect(moved.busy).toBe("root-check:m1");
    const released = connectionsReducer(moved, { type: "operation/abandoned", owner: "task.1" });
    expect([released.busy, released.busyOwner]).toEqual([null, null]);
    // A newer task holding the same operation keeps it when the older settles.
    const newer = connectionsReducer(moved, { type: "operation/started", operation: "root-check:m1", owner: "task.2" });
    expect(connectionsReducer(newer, { type: "operation/abandoned", owner: "task.1" })).toBe(newer);
    // An operation started without an owner is released only by finishing.
    const ownerless = connectionsReducer(initialConnectionsState, { type: "operation/started", operation: "export-settings" });
    expect(connectionsReducer(ownerless, { type: "operation/abandoned", owner: "task.1" })).toBe(ownerless);
    expect(connectionsReducer(ownerless, { type: "operation/finished" }).busy).toBeNull();
  });

  test("navigating abandons the reading that belonged to the previous route", () => {
    const busy: ConnectionsState = {
      ...initialConnectionsState,
      failure: "unreachable",
      notice: "Saved",
      discovery: listing,
    };

    const moved = connectionsReducer(busy, {
      type: "route/go",
      route: { kind: "detail", connectionId: "c2" },
    });

    expect(moved.route).toEqual({ kind: "detail", connectionId: "c2" });
    expect(moved.discovery).toEqual({ kind: "idle" });
    expect(moved.failure).toBeNull();
    expect(moved.notice).toBeNull();
  });

  test("a registry read that arrives older than the one in hand does not win", () => {
    const current = ready(snapshot([connection("c1")], [], 7));

    const stale = connectionsReducer(current, {
      type: "registry/loaded",
      runtime: { status: "ready", registry: snapshot([], [], 3) },
    });
    expect(readyRegistry(stale)?.documentRevision).toBe(7);

    const newer = connectionsReducer(current, {
      type: "registry/loaded",
      runtime: { status: "ready", registry: snapshot([], [], 8) },
    });
    expect(readyRegistry(newer)?.documentRevision).toBe(8);
  });

  test("replacing the registry drops every reachability reading taken against the old one", () => {
    const observed: ConnectionsState = {
      ...ready(snapshot([connection("c1")], [mount("m1", "c1")])),
      checks: { c1: { revision: "rev-1", availability: "ready" } },
      rootChecks: { m1: "Available" },
      discovery: listing,
    };

    const replaced = connectionsReducer(observed, {
      type: "registry/replaced",
      registry: snapshot([], [], 2),
      route: { kind: "settings" },
    });

    expect(replaced.checks).toEqual({});
    expect(replaced.rootChecks).toEqual({});
    expect(replaced.discovery).toEqual({ kind: "idle" });
    expect(replaced.route).toEqual({ kind: "settings" });
  });

  test("an unavailable registry keeps its failure visible", () => {
    const state = connectionsReducer(initialConnectionsState, {
      type: "registry/unavailable",
      message: "Settings document is corrupt",
    });

    expect(state.runtime).toEqual({ status: "unavailable" });
    expect(state.failure).toBe("Settings document is corrupt");
    expect(readyRegistry(state)).toBeNull();
  });
});

describe("connections selectors", () => {
  test("resolves the connection the route names, and nothing when it is gone", () => {
    const state = ready(snapshot([connection("c1"), connection("c2")]));
    const onC2 = connectionsReducer(state, {
      type: "route/go",
      route: { kind: "detail", connectionId: "c2" },
    });
    expect(routedConnection(onC2)?.connectionId).toBe("c2");

    const onMissing = connectionsReducer(state, {
      type: "route/go",
      route: { kind: "detail", connectionId: "gone" },
    });
    expect(routedConnection(onMissing)).toBeNull();
    // A list route names no connection at all.
    expect(routedConnection(state)).toBeNull();
  });
});

describe("route survival", () => {
  const registry = snapshot([connection("c1")], [mount("m1", "c1")]);

  test("leaves a route that still names something alone", () => {
    expect(survivingRoute({ kind: "list" }, registry)).toBeNull();
    expect(survivingRoute({ kind: "detail", connectionId: "c1" }, registry)).toBeNull();
    expect(survivingRoute({ kind: "mount", connectionId: "c1", mountId: "m1" }, registry))
      .toBeNull();
  });

  test("falls back to the list when the connection is gone", () => {
    expect(survivingRoute({ kind: "access", connectionId: "deleted" }, registry))
      .toEqual({ kind: "list" });
  });

  test("falls back to the owning connection when only the root is gone", () => {
    expect(survivingRoute({ kind: "mount", connectionId: "c1", mountId: "gone" }, registry))
      .toEqual({ kind: "detail", connectionId: "c1" });
    expect(survivingRoute({ kind: "forget", connectionId: "c1", mountId: "gone" }, registry))
      .toEqual({ kind: "detail", connectionId: "c1" });
  });

  test("a mount route with no root yet is still valid — it is the create form", () => {
    expect(survivingRoute({ kind: "mount", connectionId: "c1" }, registry)).toBeNull();
  });
});

describe("discovery lifetime", () => {
  test("survives while its connection is unchanged", () => {
    const registry = snapshot([connection("c1", "rev-1")]);
    expect(discoveryOutlivedItsConnection(listing, registry)).toBe(false);
  });

  test("is abandoned when the connection's revision moves", () => {
    // A new revision means different credentials or a different endpoint, so
    // the buckets on screen describe a connection that no longer exists.
    const registry = snapshot([connection("c1", "rev-2")]);
    expect(discoveryOutlivedItsConnection(listing, registry)).toBe(true);
  });

  test("is abandoned when the connection is deleted outright", () => {
    expect(discoveryOutlivedItsConnection(listing, snapshot([]))).toBe(true);
  });

  test("idle and failed listings have nothing to outlive", () => {
    const registry = snapshot([]);
    expect(discoveryOutlivedItsConnection({ kind: "idle" }, registry)).toBe(false);
    expect(discoveryOutlivedItsConnection({ kind: "failed", message: "x" }, registry))
      .toBe(false);
  });
});
