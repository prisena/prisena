import { describe, expect, test } from "bun:test";
import { inspectorApi, loadBrowserMockSeed, type ConnectionProjection } from "../src/api";
import { browserSession, cloneBrowserConnectionRegistry, replaceBrowserConnectionRegistry } from "../src/api/browserFixtures";
import { bindNativeFormatCapabilities } from "../src/api/nativeInspectorApi";
import { storageBrowserOpensFiles } from "../src/components/explorer/storageBrowserRows";
import { mockOverview, PARQUET_PAGES } from "./documentFixtures";
import { sessionBinding } from "./sessionFixtures";
import { documentReadRunsUnasked } from "../src/components/document/DocumentFileView";
import { decodeWorkspaceRoot } from "../src/api/decode";
import { entry } from "./workspace-browser-fixtures";
import { createStorageBrowserMockPort } from "../src/workbench/storageBrowserMock";
import { createStorageBrowserController, STORAGE_BROWSER_ROOT } from "../src/workbench/useStorageBrowser";
import { projectionRows } from "../src/workbench/workspaceBrowserReducer";
import { settle } from "./workspace-browser-port";

import { completeNativeCapabilities, createFakeHost, parquetOpenResult } from "./nativeHostFake";

async function observedRoot(rootId: string) {
  const queue: (() => void)[] = [];
  const controller = createStorageBrowserController({ rootId, windowRows: 50,
    port: createStorageBrowserMockPort({ schedule: (run) => { queue.push(run); } }) });
  controller.start();
  await settle();
  while (queue.length > 0) { queue.shift()!(); await settle(); }
  return controller;
}

type Invocation = { command: string; args: Record<string, unknown> };

/**
 * Runs `body` with `internals` installed as `window.__TAURI_INTERNALS__`, then
 * restores the previous `window` whether or not the body passed.
 */
async function withTauriInternals(
  internals: Record<string, unknown>,
  body: () => Promise<void>,
): Promise<void> {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: { __TAURI_INTERNALS__: internals },
  });
  try {
    await body();
  } finally {
    if (previous) Object.defineProperty(globalThis, "window", previous);
    else Reflect.deleteProperty(globalThis, "window");
  }
}

/** An IPC `invoke` that records every call and answers each through `reply`. */
function recordingInvoke(reply: (command: string) => unknown) {
  const invocations: Invocation[] = [];
  const invoke = async (command: string, args: Record<string, unknown>) => {
    invocations.push({ command, args });
    return reply(command);
  };
  return { invocations, invoke };
}

describe("Workspace discovery native facade", () => {
  test("opens a newly mounted Parquet entry without a separate Root synchronization", async () => {
    const format = "parquet";
    const root = {
      kind: "objectStore",
      rootId: `root-mounted-${format}`,
      displayName: "Warehouse",
      displayPath: "s3://warehouse/tables/",
      remote: {
        mountId: "mount.warehouse",
        connectionId: "connection.warehouse",
        connectionName: "Warehouse",
        connectionRevision: "revision.warehouse.1",
        transport: "httpsSystemTrust",
        fileOpen: { kind: "direct" },
      },
    } as const;
    const host = createFakeHost({
      job: () => ({
        privatePayload: parquetOpenResult(),
        progress: [],
      }),
      command: (command) => {
        if (command === "open_mounted_root") return { kind: "boundCaller", root };
        if (command === "get_window_workspace_root") return root;
        if (command === "describe_browser_selection") return { root: root.rootId, entry: entry("entry-mounted-parquet", "orders.parquet", {
          recognition: { kind: "candidates", candidates: [{ formatId: "parquet", callability: "unknown" }] },
        }) };
        if (command === "remove_workspace_root") return true;
        // The normal mount flow must not depend on a later registry-change
        // event or get_window_workspace_root call to seed its own cache.
        throw new Error(`unexpected command ${command}`);
      },
    });
    // The real Tauri Channel registers its callback with the IPC internals;
    // the fake host pushes each Job's events through the Channel directly.
    let callbacks = 0;
    await withTauriInternals({
      invoke: host.transport,
      transformCallback: () => ++callbacks,
      unregisterCallback: () => {},
    }, async () => {
      const capabilities = completeNativeCapabilities();
      bindNativeFormatCapabilities(() => capabilities);

      try {
        const opened = await inspectorApi.openMountedRoot(root.remote.mountId);
        expect(opened).toEqual({ kind: "boundCaller", root });
        const activation = await inspectorApi.activateBrowserSelection({ kind: "currentNameBinding",
          view: { lease: "lease-mounted-parquet", epoch: 1 }, displayId: "entry-mounted-parquet" }, `open.mounted.${format}`);
        if (activation.kind !== "opened") throw new Error("expected a new Session");
        expect(activation.overview.targetKind).toBe("parquetFile");
        expect(activation.overview.sourceAccess).toMatchObject({
          kind: "remote", connectionId: root.remote.connectionId,
          connectionRevision: root.remote.connectionRevision,
        });
        expect(host.commands()).toContain("describe_browser_selection");
        // The Open was followed on one real Tauri Channel.
        expect(callbacks).toBe(1);
        await inspectorApi.closeInspectionSession(activation.overview.sessionId);
      } finally {
        await inspectorApi.removeWorkspaceRoot(root.rootId);
      }
    });
  });
});

describe("Workspace discovery browser adapter", () => {
  test("keeps AWS bucket-region resolution exact-revision and path-free over IPC", async () => {
    const request = {
      connectionId: "connection.aws",
      connectionRevision: "revision.aws.1",
      bucket: "warehouse",
      requestId: "request.region.1",
      taskId: "task.mount.1",
    };
    const { invocations, invoke } = recordingInvoke(() => ({
      ...request,
      region: "us-west-2",
      status: "resolved",
      proof: "awsHeadBucketRegionHeader",
      remoteReadSummary: {
        policyVersion: 1,
        operation: "bucketRegionResolution",
        outcome: "succeeded",
        logicalRequests: 1,
        httpAttempts: 1,
        retries: 0,
        throttlingRetries: 0,
        admittedSourceBytes: 0,
        wireBodyBytes: 0,
        coalescingOverreadBytes: 0,
        discardedLateBodyBytes: 0,
        listPages: 0,
        listItems: 0,
        uniqueObjects: 0,
        cacheHitRequests: 0,
        cacheHitBytes: 0,
        cacheMissRequests: 0,
        cacheJoins: 0,
        cacheInsertions: 0,
        cacheEvictions: 0,
        cacheBypasses: 0,
        byteLimited: false,
        warnings: [],
        omittedWarningCount: 0,
      },
    }));

    await withTauriInternals({ invoke }, async () => {
      await expect(inspectorApi.resolveAwsBucketRegion(request)).resolves.toMatchObject({
        region: "us-west-2",
        proof: "awsHeadBucketRegionHeader",
        status: "resolved",
        remoteReadSummary: {
          operation: "bucketRegionResolution",
          admittedSourceBytes: 0,
        },
      });
      expect(invocations.at(-1)).toEqual({
        command: "resolve_aws_bucket_region",
        args: request,
      });
      expect(JSON.stringify(invocations)).not.toContain("endpoint");
      expect(JSON.stringify(invocations)).not.toContain("credential");
      expect(JSON.stringify(invocations)).not.toContain("path");
    });
  });

  test("requests explicit native recovery and normalizes the recovered registry", async () => {
    const recovered = {
      status: "ready" as const,
      registry: {
        documentRevision: 7,
        connections: [],
        mountedRoots: [],
        connectionDeletionTombstoneCount: 0,
        credentialCleanupTombstoneCount: 0,
      },
    };
    const { invocations, invoke } = recordingInvoke(() => recovered);

    await withTauriInternals({ invoke }, async () => {
      await expect(inspectorApi.recoverConnectionRegistry()).resolves.toEqual(recovered);
      expect(invocations.at(-1)).toEqual({
        command: "recover_connection_registry",
        args: {},
      });
    });
  });

  test("keeps portable file paths native while normalizing import, export, and reset", async () => {
    const registry = {
      documentRevision: 9,
      connections: [],
      mountedRoots: [],
      connectionDeletionTombstoneCount: 1,
      credentialCleanupTombstoneCount: 0,
    };
    const { invocations, invoke } = recordingInvoke((command) => {
      if (command === "export_connection_settings") {
        return { kind: "exported", documentRevision: 8 };
      }
      return { changed: true, registry };
    });

    await withTauriInternals({ invoke }, async () => {
      await expect(inspectorApi.exportConnectionSettings()).resolves.toEqual({
        kind: "exported",
        documentRevision: 8,
      });
      await expect(inspectorApi.importConnectionSettings(8)).resolves.toEqual({
        changed: true,
        registry,
      });
      await expect(inspectorApi.resetApplicationSettings(8)).resolves.toEqual({
        changed: true,
        registry,
      });
      expect(invocations).toEqual([
        { command: "export_connection_settings", args: {} },
        {
          command: "import_connection_settings",
          args: { expectedDocumentRevision: 8 },
        },
        {
          command: "reset_application_settings",
          args: { expectedDocumentRevision: 8 },
        },
      ]);
      expect(JSON.stringify(invocations)).not.toContain("path");
    });
  });

  test("manages a non-secret Connection registry through revision-bound mutations", async () => {
    const before = await inspectorApi.getConnectionRegistry();
    expect(before.status).toBe("ready");
    if (before.status !== "ready") {
      throw new Error("Mock Connection registry should be ready");
    }

    const suffix = before.registry.documentRevision.toString(36);
    const settings = {
      displayName: `Contract ${suffix}`,
      presentationOrder: 90,
      endpoint: {
        kind: "custom",
        baseUrl: "http://127.0.0.1:8333",
        signingRegion: "us-east-1",
        defaultBucketRegion: "us-east-1",
      },
      addressing: "pathStyle",
      transport: "httpCleartext",
      credentialSource: { kind: "anonymous" },
    } as const;
    const created = await inspectorApi.applyConnectionMutation({
      kind: "createConnection",
      expectedDocumentRevision: before.registry.documentRevision,
      ...settings,
    });
    expect(created.kind).toBe("applied");
    if (created.kind !== "applied" || created.target.kind !== "connection") {
      throw new Error("Mock Connection creation should commit");
    }
    // A property narrowing does not survive into a callback, so the narrowed
    // target is bound once here rather than re-proved at every use.
    const createdConnection = created.target;
    expect(created.changed).toBe(true);

    const snapshot = await inspectorApi.getConnectionRegistry();
    expect(snapshot.status).toBe("ready");
    if (snapshot.status !== "ready") {
      throw new Error("Mock Connection registry should remain ready");
    }
    const connection = snapshot.registry.connections.find(
      (candidate) => candidate.connectionId === createdConnection.connectionId,
    );
    expect(connection).toEqual({
      displayName: settings.displayName,
      presentationOrder: settings.presentationOrder,
      credentialSource: settings.credentialSource,
      access: { protocol: "s3", config: {
        endpoint: settings.endpoint, addressing: settings.addressing, transport: settings.transport,
      } },
      connectionId: createdConnection.connectionId,
      connectionRevision: createdConnection.connectionRevision,
      credentialBindingId: created.target.credentialBindingId,
      availability: "unchecked",
    });

    await expect(inspectorApi.checkConnection({
      connectionId: connection!.connectionId,
      connectionRevision: connection!.connectionRevision,
      requestId: `request.contract.${suffix}`,
    })).resolves.toMatchObject({
      requestId: `request.contract.${suffix}`,
      outcome: {
        availability: "ready",
        proof: "localConstructionOnly",
      },
    });

    const mounted = await inspectorApi.applyConnectionMutation({
      kind: "createMountedRoot",
      expectedDocumentRevision: snapshot.registry.documentRevision,
      connectionId: connection!.connectionId,
      displayName: "Warehouse",
      bucket: "warehouse",
      prefix: "tables/orders",
      regionBinding: { kind: "connectionDefault" },
    });
    expect(mounted.kind).toBe("applied");
    if (mounted.kind !== "applied" || mounted.target.kind !== "mountedRoot") {
      throw new Error("Mock Mounted Root creation should commit");
    }
    const mountedRoot = mounted.target;
    const afterMount = await inspectorApi.getConnectionRegistry();
    expect(afterMount.status === "ready"
      ? afterMount.registry.mountedRoots.find(
        (candidate) => candidate.mountId === mountedRoot.mountId,
      )
      : null).toEqual({
        mountId: mountedRoot.mountId,
        connectionId: connection!.connectionId,
        displayName: "Warehouse",
        root: { protocol: "s3", config: {
          bucket: "warehouse", prefix: "tables/orders", regionBinding: { kind: "connectionDefault" },
        } },
      });

    await expect(inspectorApi.revokePreviousConnectionRevisions({
      connectionId: connection!.connectionId,
      currentConnectionRevision: connection!.connectionRevision,
      requestId: `request.revoke.${suffix}`,
    })).resolves.toMatchObject({
      requestId: `request.revoke.${suffix}`,
      outcome: {
        revokedRevisionCount: 0,
        affectedActiveLeaseCount: 0,
      },
    });
  });

  test("projects a Mounted Root and opens its recognized remote Parquet entry", async () => {
    const opened = await inspectorApi.openMountedRoot(
      "mount.mock.warehouse",
      "focusOrOpen",
    );
    expect(opened.kind).toBe("boundCaller");
    if (opened.kind !== "boundCaller") {
      throw new Error("Mock Mounted Root should bind the caller");
    }
    expect(opened.root).toEqual({
      kind: "objectStore",
      rootId: "mock-object-store-root-mount-mock-warehouse",
      displayName: "Warehouse",
      displayPath: "s3://warehouse/tables/orders",
      remote: { mountId: "mount.mock.warehouse", connectionId: "connection.mock", connectionName: "Local S3-compatible",
        connectionRevision: "revision.mock.1", transport: "httpCleartext", fileOpen: { kind: "direct" } },
    });
    const controller = await observedRoot(opened.root.rootId);
    const projection = controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.projection;
    const candidate = projection ? projectionRows(projection).find((item) => item.kind === "file" && item.recognition.kind === "candidates") : undefined;
    if (!candidate) throw new Error("Mock remote Parquet candidate is required");
    const intention = controller.openSelection(STORAGE_BROWSER_ROOT, candidate.displayId);
    if (!intention) throw new Error("Mock Browser selection is required");
    const activation = await inspectorApi.activateBrowserSelection(intention, "open-request-1");
    expect(activation.kind).toBe("opened");
    controller.dispose();
    const check = {
      mountId: "mount.mock.warehouse",
      connectionRevision: "revision.mock.1",
      requestId: "request.mock.mount-check.1",
      taskId: "task.mock.mount-check.1",
      rootGeneration: 1,
    };
    await expect(inspectorApi.checkMountedRoot(check)).resolves.toMatchObject({
      ...check,
      status: "available",
      proof: "headBucket",
      remoteReadSummary: {
        operation: "mountedRootCheck",
        outcome: "succeeded",
        logicalRequests: 1,
        httpAttempts: 1,
        admittedSourceBytes: 0,
      },
    });
    expect(await inspectorApi.removeWorkspaceRoot(opened.root.rootId)).toBe(true);
  });

  test("keeps Bucket Discovery pagination opaque and task-bound", async () => {
    const task = {
      connectionId: "connection.mock",
      connectionRevision: "revision.mock.1",
      taskId: "task.mock.1",
      pageSize: 2,
    };
    const first = await inspectorApi.discoverBuckets({ ...task, requestId: "request.mock.1" });
    expect(first.capability).toBe("available");
    expect(first.page.paging).toBe("boundedSnapshot");
    expect(first.page.buckets).toHaveLength(2);
    expect(first.remoteReadSummary).toMatchObject({
      operation: "bucketDiscovery",
      outcome: "succeeded",
      logicalRequests: 1,
    });
    expect(first.nextCursor).toBeTruthy();
    if (!first.nextCursor) throw new Error("Mock continuation is required");

    const second = await inspectorApi.discoverBuckets({
      ...task,
      requestId: "request.mock.2",
      cursor: first.nextCursor,
    });
    expect(second.page.buckets).toHaveLength(2);
    expect(second.page.hasMore).toBe(false);
    expect(second.nextCursor).toBeUndefined();

    await expect(inspectorApi.discoverBuckets({
      ...task,
      requestId: "request.mock.3",
      cursor: first.nextCursor,
    })).rejects.toThrow("invalid or stale");
  });

  test("Browser mock Open retains recordings, focuses by view and keeps Sessions when its Root closes", async () => {
    const seed = await loadBrowserMockSeed();
    if (!seed) throw new Error("The Browser Mock records no document");
    const picked = await inspectorApi.pickWorkspaceRoot();
    if (picked.kind !== "boundCaller") throw new Error("Mock Workspace Root is required");
    const controller = await observedRoot(picked.root.rootId);
    try {
      const projection = controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.projection;
      const candidate = projection ? projectionRows(projection).find((item) => item.name.display === "prisena-demo.parquet") : undefined;
      if (!candidate) throw new Error("Mock Browser candidate is required");
      const intention = controller.openSelection(STORAGE_BROWSER_ROOT, candidate.displayId);
      if (!intention) throw new Error("Mock Browser selection is required");
      const opened = await inspectorApi.activateBrowserSelection(intention, "mock-browser-open");
      if (opened.kind !== "opened") throw new Error("Expected a new recorded Session");
      expect(opened.overview.document).toEqual(seed.overview.document);
      expect(opened.overview.sourceRevision).toBe(seed.overview.sourceRevision);
      expect((await inspectorApi.activateBrowserSelection(intention, "mock-browser-focus")).kind).toBe("focusSession");
      const fresh = await inspectorApi.activateBrowserSelection(intention, "mock-browser-fresh", undefined, { intent: "fresh" });
      if (fresh.kind !== "opened") throw new Error("Fresh must replay a new recorded Session");
      expect(fresh.overview.sessionId).not.toBe(opened.overview.sessionId);
      expect(fresh.overview.document).toEqual(seed.overview.document);
      await expect(inspectorApi.activateBrowserSelection({ ...intention, view: { ...intention.view, epoch: intention.view.epoch + 1 } }, "stale-browser-view"))
        .rejects.toThrow("storageBrowserOpenUnavailable");
      expect(await inspectorApi.removeWorkspaceRoot(picked.root.rootId)).toBe(true);
      await expect(inspectorApi.activateBrowserSelection(intention, "removed-browser-root")).rejects.toThrow("storageBrowserOpenUnavailable");
      await inspectorApi.pickWorkspaceRoot();
      await expect(inspectorApi.activateBrowserSelection(intention, "retired-browser-view")).rejects.toThrow("storageBrowserOpenUnavailable");
      expect((await inspectorApi.openLatestRevision(opened.overview.sessionId, "retained-session-reopen")).kind).toBe("opened");
    } finally { controller.dispose(); }
  });
});

test("restored HDFS settings cannot publish S3 mock success or request an AWS sheet", async () => {
  const previous = cloneBrowserConnectionRegistry();
  const connection: ConnectionProjection = {
    connectionId: "connection.hdfs.consumer", connectionRevision: "revision.hdfs.consumer",
    displayName: "HDFS", presentationOrder: 0, credentialBindingId: "binding.hdfs.consumer",
    credentialSource: { kind: "vaultStatic" }, availability: "unchecked",
    access: { protocol: "hdfs", config: {
      schemaVersion: 1, realm: "EXAMPLE.COM", clientPrincipal: "viewer@EXAMPLE.COM",
      kdcEndpoints: [{ host: "kdc.example", port: 88 }],
      nameNode: { endpoint: { host: "nn.example", port: 8020 }, servicePrincipal: "nn/nn.example@EXAMPLE.COM" },
      dataNodeMappings: [{ advertisedEndpoint: { host: "dn.example", port: 9866 },
        connectEndpoint: { host: "dn.example", port: 9868 }, servicePrincipal: "dn/dn.example@EXAMPLE.COM" }],
      protection: "aes256Sha2GssapiPrivacyV1",
    } },
  };
  replaceBrowserConnectionRegistry({
    ...previous, connections: [connection], mountedRoots: [{
      mountId: "mount.hdfs.consumer", connectionId: connection.connectionId, displayName: "Data",
      root: { protocol: "hdfs", config: { absolutePath: "/data" } },
    }],
  });
  const request = {
    connectionId: connection.connectionId, connectionRevision: connection.connectionRevision,
    requestId: "request.hdfs.consumer", taskId: "task.hdfs.consumer",
  };
  try {
    await expect(inspectorApi.checkConnection(request)).rejects.toThrow("HDFS operations are not implemented");
    await expect(inspectorApi.openMountedRoot("mount.hdfs.consumer")).rejects.toThrow("unsupportedConnectionProtocol");
    await expect(inspectorApi.discoverBuckets({ ...request, pageSize: 10 })).rejects.toThrow("HDFS operations are not implemented");
    await expect(inspectorApi.resolveAwsBucketRegion({ ...request, bucket: "bucket" })).rejects.toThrow("HDFS operations are not implemented");
    await expect(inspectorApi.checkMountedRoot({ ...request, mountId: "mount.hdfs.consumer" })).rejects.toThrow("HDFS operations are not implemented");
    await expect(inspectorApi.applyConnectionMutation({
      kind: "replaceConnectionAccess", expectedDocumentRevision: previous.documentRevision,
      connectionId: connection.connectionId, expectedConnectionRevision: connection.connectionRevision,
      endpoint: { kind: "awsRegional", region: "us-east-1" }, addressing: "pathStyle", transport: "httpsSystemTrust",
      credential: { kind: "replace", source: { kind: "vaultStatic" } },
    })).rejects.toThrow("HDFS operations are not implemented");
    const current = await inspectorApi.getConnectionRegistry();
    expect(current.status === "ready" && current.registry.connections[0]?.availability).toBe("unchecked");
  } finally {
    replaceBrowserConnectionRegistry(previous);
  }
});

test("an SFTP Mount has a presentation-only Open Copy profile and retains its protocol (WP12g)", async () => {
  const previous = cloneBrowserConnectionRegistry();
  const connection: ConnectionProjection = {
    connectionId: "connection.sftp.mock", connectionRevision: "revision.sftp.mock", displayName: "Archive",
    presentationOrder: 1, credentialBindingId: "binding.sftp.mock", credentialSource: { kind: "vaultStatic" },
    availability: "unchecked",
    access: { protocol: "sftp", config: {
      schemaVersion: 1, host: "sftp.example.test", port: 22, username: "browse", authentication: "openSshPrivateKey",
    } },
  };
  replaceBrowserConnectionRegistry({
    ...previous, connections: [...previous.connections, connection], mountedRoots: [...previous.mountedRoots, {
      mountId: "mount.sftp.mock", connectionId: connection.connectionId, displayName: "Exports",
      root: { protocol: "sftp", config: { absolutePath: "/srv/exports" } },
    }],
  });
  const descriptor = Object.getOwnPropertyDescriptor(globalThis, "window");
  const check = { connectionId: connection.connectionId, connectionRevision: connection.connectionRevision, requestId: "request.sftp.mock" };
  try {
    // Without the opt-in path, refused as natively; never an HDFS error.
    let message = "";
    try { await inspectorApi.openMountedRoot("mount.sftp.mock"); } catch (error) { message = String(error); }
    expect(message).toContain("unsupportedConnectionProtocol");
    expect(message).not.toMatch(/HDFS/);
    await expect(inspectorApi.checkConnection(check)).rejects.toThrow("unsupportedConnectionProtocol");
    await expect(inspectorApi.checkMountedRoot({ ...check, mountId: "mount.sftp.mock", taskId: "task.sftp.mock" }))
      .rejects.toThrow("unsupportedConnectionProtocol");
    // In the preview, a remote-directory Root with illustrative copy consent.
    // The fixture does not prove native Open Copy orchestration.
    Object.defineProperty(globalThis, "window", {
      configurable: true, writable: true, value: { location: { search: "?storageBrowser=mock" } },
    });
    const opened = await inspectorApi.openMountedRoot("mount.sftp.mock");
    if (opened.kind !== "boundCaller") throw new Error("expected the caller Window to bind the Root");
    expect(opened.root.kind).toBe("remoteDirectory");
    expect(opened.root.remote?.transport).toBe("sshPinnedHostKey");
    expect(opened.root.displayPath).toBe("sftp://browse@sftp.example.test:22/srv/exports");
    expect(storageBrowserOpensFiles(opened.root)).toBe(true);
    expect(opened.root.remote?.fileOpen).toEqual({ kind: "copy", limitBytes: 512 * 1024 * 1024 });
    // Its Connection Check is local only, as natively on the opt-in path.
    expect((await inspectorApi.checkConnection(check)).outcome).toEqual({ availability: "ready", proof: "localConstructionOnly" });
  } finally {
    if (descriptor) Object.defineProperty(globalThis, "window", descriptor);
    else Reflect.deleteProperty(globalThis, "window");
    replaceBrowserConnectionRegistry(previous);
  }
});

test("an FTPS Mock Mount has a copy profile, and trust commands name only references (WP12g)", async () => {
  const previous = cloneBrowserConnectionRegistry();
  const connection: ConnectionProjection = {
    connectionId: "connection.ftps.mock", connectionRevision: "revision.ftps.mock", displayName: "Partner",
    presentationOrder: 1, credentialBindingId: "binding.ftps.mock", credentialSource: { kind: "vaultStatic" },
    availability: "unchecked",
    access: { protocol: "ftps", config: {
      schemaVersion: 1, host: "ftp.example.test", port: 990, mode: "implicit", username: "partner",
    } },
    certificateObservation: {
      observationId: `ftps-certificate-observation-${"0".repeat(31)}7`, kind: "firstContact", host: "ftp.example.test",
      port: 990, fingerprint: Array.from({ length: 32 }, () => "CD").join(":"),
      facts: { subjectAlternativeNames: [], unshownAlternativeNames: 0 }, trustEpoch: 0, observedAtUnixMs: 1,
    },
  };
  replaceBrowserConnectionRegistry({
    ...previous, connections: [...previous.connections, connection], mountedRoots: [...previous.mountedRoots, {
      mountId: "mount.ftps.mock", connectionId: connection.connectionId, displayName: "Outbox",
      root: { protocol: "ftps", config: { absolutePath: "/pub/outbox" } },
    }],
  });
  const descriptor = Object.getOwnPropertyDescriptor(globalThis, "window");
  const check = { connectionId: connection.connectionId, connectionRevision: connection.connectionRevision, requestId: "request.ftps.mock" };
  try {
    // Without the opt-in path, refused as natively; never another protocol's error.
    let message = "";
    try { await inspectorApi.openMountedRoot("mount.ftps.mock"); } catch (error) { message = String(error); }
    expect(message).toContain("unsupportedConnectionProtocol");
    await expect(inspectorApi.checkConnection(check)).rejects.toThrow("unsupportedConnectionProtocol");
    await expect(inspectorApi.checkMountedRoot({ ...check, mountId: "mount.ftps.mock", taskId: "task.ftps.mock" }))
      .rejects.toThrow("unsupportedConnectionProtocol");
    Object.defineProperty(globalThis, "window", {
      configurable: true, writable: true, value: { location: { search: "?storageBrowser=mock" } },
    });
    const opened = await inspectorApi.openMountedRoot("mount.ftps.mock");
    if (opened.kind !== "boundCaller") throw new Error("expected the caller Window to bind the Root");
    expect(opened.root.kind).toBe("remoteDirectory");
    expect(opened.root.remote?.transport).toBe("ftpsPinnedCertificate");
    expect(opened.root.displayPath).toBe("ftps://partner@ftp.example.test:990/pub/outbox");
    expect(storageBrowserOpensFiles(opened.root)).toBe(true);
    expect(opened.root.remote?.fileOpen).toEqual({ kind: "copy", limitBytes: 512 * 1024 * 1024 });
    expect((await inspectorApi.checkConnection(check)).outcome).toEqual({ availability: "ready", proof: "localConstructionOnly" });
    // An unresolved first contact stops Check Path at the certificate.
    const rootCheck = { mountId: "mount.ftps.mock", connectionRevision: connection.connectionRevision, requestId: "ftps-check.1" };
    expect((await inspectorApi.checkFtpsMountedRoot(rootCheck)).outcome).toEqual({
      kind: "refused", cause: "certificateAwaitingReview",
      issue: { code: "trustChanged", recovery: "awaitTrustRepair", message: "TrustChanged" },
    });
    // Confirmation names only the opaque reference; a stale one is refused.
    const revision = cloneBrowserConnectionRegistry().documentRevision;
    await expect(inspectorApi.confirmFtpsCertificate({
      expectedDocumentRevision: revision, connectionId: connection.connectionId, observationId: "ftps-certificate-observation-stale",
    })).rejects.toThrow("ftpsCertificateObservationStale");
    await expect(inspectorApi.confirmFtpsCertificate({
      expectedDocumentRevision: -1, connectionId: connection.connectionId, observationId: connection.certificateObservation!.observationId,
    })).rejects.toThrow("invalid");
    const confirmed = await inspectorApi.confirmFtpsCertificate({
      expectedDocumentRevision: revision, connectionId: connection.connectionId, observationId: connection.certificateObservation!.observationId,
    });
    expect(confirmed.kind === "confirmed" && confirmed.target).toEqual({
      kind: "connection", connectionId: connection.connectionId,
      connectionRevision: connection.connectionRevision, credentialBindingId: connection.credentialBindingId,
    });
    const trusted = cloneBrowserConnectionRegistry().connections.find((item) => item.connectionId === connection.connectionId);
    expect(trusted?.certificateTrust?.trustEpoch).toBe(1);
    expect(trusted?.certificateObservation).toBeUndefined();
    const checked = await inspectorApi.checkFtpsMountedRoot({ ...rootCheck, requestId: "ftps-check.2" });
    expect(checked.trustEpoch).toBe(1);
    expect(checked.outcome.kind).toBe("directory");
    await expect(inspectorApi.clearFtpsCertificateObservation({ connectionId: connection.connectionId, observationId: "gone" }))
      .rejects.toThrow("ftpsCertificateObservationStale");
  } finally {
    if (descriptor) Object.defineProperty(globalThis, "window", descriptor);
    else Reflect.deleteProperty(globalThis, "window");
    replaceBrowserConnectionRegistry(previous);
  }
});

test("FTPS creation and access edits request the native password sheet without publishing a mock secret", async () => {
  const previous = cloneBrowserConnectionRegistry();
  try {
    const config = { schemaVersion: 1, host: "ftp.example.test", port: 21, mode: "explicit", username: "partner" } as const;
    await expect(inspectorApi.applyConnectionMutation({
      kind: "createFtpsConnection", expectedDocumentRevision: previous.documentRevision,
      displayName: "Partner", presentationOrder: 3, config,
    })).resolves.toEqual({ kind: "nativeStaticCredentialHandoffRequired" });
    // An FTPS access edit of another protocol's Connection is refused.
    const s3 = previous.connections[0];
    await expect(inspectorApi.applyConnectionMutation({
      kind: "replaceFtpsConnectionAccess", expectedDocumentRevision: previous.documentRevision,
      connectionId: s3.connectionId, expectedConnectionRevision: s3.connectionRevision, config,
    })).rejects.toThrow("Connection protocol cannot change");
    expect(cloneBrowserConnectionRegistry()).toEqual(previous);
  } finally {
    replaceBrowserConnectionRegistry(previous);
  }
});

test("HDFS creation requests native import without publishing a mock credential or Connection", async () => {
  const previous = cloneBrowserConnectionRegistry();
  const request: Extract<import("../src/api").ConnectionMutation, { kind: "createHdfsConnection" }> = {
    kind: "createHdfsConnection", expectedDocumentRevision: previous.documentRevision,
    displayName: "HDFS", presentationOrder: 0, config: {
      schemaVersion: 1, realm: "EXAMPLE.COM", clientPrincipal: "viewer@EXAMPLE.COM",
      kdcEndpoints: [{ host: "kdc.example", port: 88 }],
      nameNode: { endpoint: { host: "nn.example", port: 8020 }, servicePrincipal: "nn/explicit@EXAMPLE.COM" },
      dataNodeMappings: [{ advertisedEndpoint: { host: "dn.example", port: 9866 },
        connectEndpoint: { host: "dn.example", port: 9868 }, servicePrincipal: "dn/explicit@EXAMPLE.COM" }],
      protection: "aes256Sha2GssapiPrivacyV1",
    },
  };
  expect(await inspectorApi.applyConnectionMutation(request)).toEqual({ kind: "nativeStaticCredentialHandoffRequired" });
  expect(cloneBrowserConnectionRegistry()).toEqual(previous);
});


test("mounted S3 Browser Open preserves remote live-read policy and Local stays local", async () => {
  const original = cloneBrowserConnectionRegistry();
  const configured = cloneBrowserConnectionRegistry();
  const connection = configured.connections.find((item) => item.connectionId === "connection.mock");
  const mount = configured.mountedRoots.find((item) => item.mountId === "mount.mock.warehouse");
  if (!connection || connection.access.protocol !== "s3" || !mount || mount.root.protocol !== "s3") throw new Error("S3 fixture required");
  connection.displayName = "Reviewed S3";
  connection.connectionRevision = "revision.mock.reviewed";
  mount.displayName = "Reviewed Warehouse";
  replaceBrowserConnectionRegistry(configured);
  const sessions: string[] = [];
  const controllers: Awaited<ReturnType<typeof observedRoot>>[] = [];
  try {
    const mounted = await inspectorApi.openMountedRoot(mount.mountId);
    if (mounted.kind !== "boundCaller") throw new Error("S3 Root must bind caller");
    const remoteController = await observedRoot(mounted.root.rootId);
    controllers.push(remoteController);
    const open = async (controller: typeof remoteController, id: string) => {
      const projection = controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.projection;
      const candidate = projection ? projectionRows(projection).find((item) => item.name.display === "prisena-demo.parquet") : undefined;
      const selection = candidate ? controller.openSelection(STORAGE_BROWSER_ROOT, candidate.displayId) : null;
      if (!selection) throw new Error("Browser candidate required");
      const result = await inspectorApi.activateBrowserSelection(selection, id);
      if (result.kind === "focusSession") return browserSession(result.attachment.sessionHandle).overview;
      sessions.push(result.overview.sessionId);
      return result.overview;
    };
    const remote = await open(remoteController, "s3-policy-regression");
    expect(remote.sourceAccess?.kind).toBe("remote");
    expect(decodeWorkspaceRoot(mounted.root)).toMatchObject({ kind: "objectStore", displayName: mount.displayName,
      remote: { mountId: mount.mountId, connectionId: connection.connectionId, connectionName: connection.displayName,
        connectionRevision: connection.connectionRevision, transport: connection.access.config.transport, fileOpen: { kind: "direct" } } });
    expect(remote.sourceAccess).toMatchObject({ kind: "remote", connectionId: connection.connectionId,
      connectionName: connection.displayName, connectionRevision: connection.connectionRevision,
      transport: connection.access.config.transport, httpWarning: connection.access.config.transport === "httpCleartext" });
    expect(documentReadRunsUnasked(sessionBinding({ overview: remote }), completeNativeCapabilities(), PARQUET_PAGES.filePreview)).toBe(false);
    await inspectorApi.removeWorkspaceRoot(mounted.root.rootId);
    const picked = await inspectorApi.pickWorkspaceRoot();
    if (picked.kind !== "boundCaller") throw new Error("Local Root must bind caller");
    const localController = await observedRoot(picked.root.rootId);
    controllers.push(localController);
    const local = await open(localController, "local-policy-control");
    expect(local.sourceAccess?.kind).toBe("local");
    expect(documentReadRunsUnasked(sessionBinding({ overview: local }), completeNativeCapabilities(), PARQUET_PAGES.filePreview)).toBe(true);
    await inspectorApi.removeWorkspaceRoot(picked.root.rootId);
  } finally {
    for (const controller of controllers) controller.dispose();
    for (const id of sessions) await inspectorApi.closeInspectionSession(id);
    replaceBrowserConnectionRegistry(original);
  }
});
