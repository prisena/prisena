import { describe, expect, test } from "bun:test";
import { inspectorApi, loadBrowserMockSeed, type ConnectionProjection } from "../src/api";
import { cloneBrowserConnectionRegistry, replaceBrowserConnectionRegistry } from "../src/api/browserFixtures";
import { bindNativeFormatCapabilities } from "../src/api/nativeInspectorApi";
import { storageBrowserOpensFiles } from "../src/components/explorer/storageBrowserRows";
import { mockOverview } from "./documentFixtures";
import { completeNativeCapabilities, createFakeHost, parquetOpenResult } from "./nativeHostFake";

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
      rootId: `root.mounted.${format}`,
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
    const entry = {
      entryId: `entry.mounted.${format}`,
      structuralKind: "file",
      name: "orders.parquet",
      relativeDisplayPath: "orders.parquet",
    };
    const host = createFakeHost({
      job: () => ({
        privatePayload: parquetOpenResult(),
        progress: [],
      }),
      command: (command) => {
        if (command === "open_mounted_root") return { kind: "boundCaller", root };
        if (command === "list_workspace_entries") return {
          rootId: root.rootId, generation: 1, truncated: false,
          items: [{ ...entry, recognition: { status: "checking" } }],
        };
        if (command === "recognize_workspace_entries") return {
          rootId: root.rootId, generation: 1, remaining: 0,
          items: [{ ...entry, recognition: { status: "candidate", targetKind: format } }],
        };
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
        const page = await inspectorApi.listWorkspaceEntries(root.rootId);
        await inspectorApi.recognizeWorkspaceEntries(root.rootId, page.generation);
        const activation = await inspectorApi.activateWorkspaceEntry(
          root.rootId, entry.entryId, "focusOrOpen", `open.mounted.${format}`,
        );
        if (activation.kind !== "opened") throw new Error("expected a new Session");
        expect(activation.overview.targetKind).toBe("parquetFile");
        expect(activation.overview.sourceAccess).toMatchObject({
          kind: "remote", connectionId: root.remote.connectionId,
          connectionRevision: root.remote.connectionRevision,
        });
        expect(host.commands()).not.toContain("get_window_workspace_root");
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
  test("keeps an explicit empty relative path for a mounted root's own entry", async () => {
    await withTauriInternals({
      invoke: async () => ({
        rootId: "root.table",
        generation: 1,
        items: [{
          entryId: "entry.mounted-root",
          structuralKind: "directory",
          recognition: { status: "notTarget" },
          name: "orders",
          relativeDisplayPath: "",
        }],
        truncated: false,
      }),
    }, async () => {
      const page = await inspectorApi.listWorkspaceEntries("root.table");
      expect(page.items[0]).toMatchObject({
        structuralKind: "directory",
        recognition: { status: "notTarget" },
        relativeDisplayPath: "",
      });
    });
  });

  test("keeps a native child page bound to its opaque parent identity", async () => {
    await withTauriInternals({
      invoke: async () => ({
        rootId: "root.remote",
        parentEntryId: "entry.table",
        generation: 4,
        items: [],
        truncated: false,
      }),
    }, async () => {
      await expect(
        inspectorApi.listWorkspaceEntries("root.remote", "entry.table"),
      ).resolves.toMatchObject({
        rootId: "root.remote",
        parentEntryId: "entry.table",
        generation: 4,
      });
    });
  });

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
      rootId: "mock-object-store-root-mount.mock.warehouse",
      displayName: "mount.mock.warehouse",
      displayPath: "s3://mock/mount.mock.warehouse",
    });
    const page = await inspectorApi.listWorkspaceEntries(opened.root.rootId);
    expect(page.items).toEqual([expect.objectContaining({
      structuralKind: "file",
      recognition: { status: "checking" },
      name: "remote_orders.parquet",
    })]);
    const recognition = await inspectorApi.recognizeWorkspaceEntries(
      opened.root.rootId,
      page.generation,
    );
    const candidate = recognition.items.find(
      (entry) => entry.recognition.status === "candidate"
        && entry.recognition.targetKind === "parquet",
    );
    expect(candidate?.name).toBe("remote_orders.parquet");
    if (!candidate) throw new Error("Mock remote Parquet candidate is required");
    const activation = await inspectorApi.activateWorkspaceEntry(
      opened.root.rootId,
      candidate.entryId,
      "focusOrOpen",
      "open-request-1",
    );
    expect(activation.kind).toBe("opened");
    const check = {
      mountId: "mount.mock.warehouse",
      connectionRevision: "revision.mock.1",
      requestId: "request.mock.mount-check.1",
      taskId: "task.mock.mount-check.1",
      rootGeneration: page.generation,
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

  test("provides lazy opaque discovery and exact-revision activation semantics", async () => {
    // The mock-seeded application opens the recorded document of its seed
    // entry before its first paint; activating that entry focuses it.
    const seed = await loadBrowserMockSeed();
    if (seed === null) throw new Error("The Browser Mock records no document");
    const picked = await inspectorApi.pickWorkspaceRoot();
    expect(picked.kind).toBe("boundCaller");
    if (picked.kind !== "boundCaller") {
      throw new Error("Mock Workspace Root is required");
    }
    expect(picked.root.kind).toBe("localDirectory");
    const { rootId } = picked.root;
    const activate = (entryId: string, mode: "focusOrOpen" | "fresh", openRequestId: string) => (
      inspectorApi.activateWorkspaceEntry(rootId, entryId, mode, openRequestId)
    );

    const firstRootPage = await inspectorApi.listWorkspaceEntries(rootId);
    expect(firstRootPage.items.every(
      (entry) => entry.recognition.status === "checking",
    )).toBe(true);
    expect(firstRootPage.nextCursor).toBeTruthy();
    const rootRecognition = await inspectorApi.recognizeWorkspaceEntries(
      rootId,
      firstRootPage.generation,
    );
    const directory = rootRecognition.items.find(
      (entry) => entry.structuralKind === "directory"
        && entry.recognition.status !== "candidate",
    );
    const primary = rootRecognition.items.find(
      (entry) => entry.recognition.status === "candidate"
        && entry.recognition.targetKind === "parquet",
    );
    expect(directory?.entryId).not.toBe(directory?.relativeDisplayPath);
    expect(primary?.name).toBe(mockOverview.sourceName);
    if (!directory || !primary) throw new Error("Mock root entries are required");

    const childPage = await inspectorApi.listWorkspaceEntries(rootId, directory.entryId);
    expect(childPage.parentEntryId).toBe(directory.entryId);
    expect(childPage.items.every(
      (entry) => entry.parentEntryId === directory.entryId,
    )).toBe(true);
    expect(childPage.items.every(
      (entry) => entry.recognition.status === "checking",
    )).toBe(true);
    const childRecognition = await inspectorApi.recognizeWorkspaceEntries(
      rootId,
      childPage.generation,
    );

    const refreshedRootPage = await inspectorApi.listWorkspaceEntries(rootId);
    expect(refreshedRootPage.generation).toBeGreaterThan(firstRootPage.generation);

    const existingPrimary = await activate(primary.entryId, "focusOrOpen", "open-request-2");
    expect(existingPrimary.kind).toBe("existing");
    if (existingPrimary.kind !== "existing") {
      throw new Error("Primary mock Session should already be open");
    }
    expect(existingPrimary.sessionIds).toContain(seed.overview.sessionId);
    expect(existingPrimary.sourceRevision).toBe(seed.overview.sourceRevision);

    const childCandidate = childRecognition.items.find(
      (entry) => entry.parentEntryId === directory.entryId
        && entry.recognition.status === "candidate"
        && entry.recognition.targetKind === "parquet",
    );
    if (!childCandidate) throw new Error("Mock child candidate is required");
    const firstOpen = await activate(childCandidate.entryId, "focusOrOpen", "open-request-3");
    expect(firstOpen.kind).toBe("opened");
    if (firstOpen.kind !== "opened") throw new Error("Mock open is required");

    const exactFocus = await activate(childCandidate.entryId, "focusOrOpen", "open-request-4");
    expect(exactFocus).toEqual({
      kind: "existing",
      sessionIds: [firstOpen.overview.sessionId],
      sourceRevision: firstOpen.overview.sourceRevision,
    });

    const freshOpen = await activate(childCandidate.entryId, "fresh", "open-request-5");
    expect(freshOpen.kind).toBe("opened");
    if (freshOpen.kind === "opened") {
      expect(freshOpen.overview.sessionId).not.toBe(firstOpen.overview.sessionId);
      expect(freshOpen.overview.sourceRevision).toBe(firstOpen.overview.sourceRevision);
    }

    expect(await inspectorApi.removeWorkspaceRoot(rootId)).toBe(true);
    await expect(inspectorApi.listWorkspaceEntries(rootId)).rejects.toThrow("not open");

    // Removing discovery does not close revision-bound Inspection Sessions.
    await inspectorApi.pickWorkspaceRoot();
    const afterReopen = await activate(childCandidate.entryId, "focusOrOpen", "open-request-6");
    expect(afterReopen.kind).toBe("existing");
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
    await expect(inspectorApi.openMountedRoot("mount.hdfs.consumer")).rejects.toThrow("HDFS operations are not implemented");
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
