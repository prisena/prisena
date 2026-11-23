import { expect, test } from "bun:test";
import { browserConnectionRegistry } from "../src/api/browserConnectionMock";
import { readConnectionRegistry } from "../src/api/connections";
import { connectionsReducer, initialConnectionsState } from "../src/components/connections/connectionsState";
import { validateHdfsConfigurationImport } from "../src/generated/wire/validators";

test("Browser Mock Connections fixtures decode through the generated registry schema", async () => {
  expect(await readConnectionRegistry()).toEqual(browserConnectionRegistry);
});

test("the Hadoop import wire omits an unconfigured protection minimum", () => {
  const draft = {
    nameservice: "sample",
    authentication: { kind: "simple" },
    nameNodes: [{ endpoint: { host: "nn.sample", port: 8020 } }],
    minimumProtection: "followCluster",
    dataNodeAddressMode: "hostname",
  };
  const accepts = (fields: object) => validateHdfsConfigurationImport({ kind: "draft", draft: { ...draft, ...fields } });
  expect(accepts({})).toBe(true);
  expect(accepts({ dataNodeProtection: ["privacy"] })).toBe(true);
  expect(accepts({ nameNodeProtection: null })).toBe(false);
  expect(accepts({ dataNodeProtection: ["none"] })).toBe(false);
  expect(accepts({ nameNodeProtection: [] })).toBe(false);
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
