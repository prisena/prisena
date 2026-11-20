import { expect, test } from "bun:test";
import { browserConnectionRegistry } from "../src/api/browserConnectionMock";
import { readConnectionRegistry } from "../src/api/connections";
import { connectionsReducer, initialConnectionsState } from "../src/components/connections/connectionsState";

test("Browser Mock Connections fixtures decode through the generated registry schema", async () => {
  expect(await readConnectionRegistry()).toEqual(browserConnectionRegistry);
});

test("a late mutation response cannot restore a removed Connection or Mount route", () => {
  if (browserConnectionRegistry.kind !== "ready") throw new Error("expected a ready fixture");
  const original = browserConnectionRegistry.registry;
  const selected = connectionsReducer(initialConnectionsState, {
    type: "route/go", route: { kind: "mount", connectionId: "connection.demo", mountId: "mount.demo" },
  });
  const current = connectionsReducer(selected, {
    type: "registry/loaded", runtime: { kind: "ready", registry: {
      ...original, documentRevision: 3,
      connections: original.connections.filter((connection) => connection.connectionId !== "connection.demo"),
      mountedRoots: [],
    } },
  });
  const late = connectionsReducer(current, {
    type: "operation/finished", route: { kind: "detail", connectionId: "connection.demo" },
    registry: { ...original, documentRevision: 2 },
  });
  expect(late.route).toEqual({ kind: "list" });
  expect(late.runtime).toEqual(current.runtime);
});
