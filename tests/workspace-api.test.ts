import { describe, expect, test } from "bun:test";
import { inspectorApi, loadBrowserMockSeed } from "../src/api";
import { bindNativeFormatCapabilities } from "../src/api/nativeInspectorApi";
import { mockOverview } from "./documentFixtures";
import { completeNativeCapabilities, createFakeHost, parquetOpenResult } from "./nativeHostFake";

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
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
    // The real Tauri Channel registers its callback with the IPC internals;
    // the fake host pushes each Job's events through the Channel directly.
    let callbacks = 0;
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        __TAURI_INTERNALS__: {
          invoke: host.transport,
          transformCallback: () => ++callbacks,
          unregisterCallback: () => {},
        },
      },
    });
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
      expect(activation.overview.worker).toMatchObject({ workerGroupId: "prisena.plugin.parquet.v1" });
      expect(host.calls.find((call) => call.command === "accept_workspace_entry_source")?.args).toEqual({
        request: {
          operationKey: `${format}.open.v1`, openRequestId: `open.mounted.${format}`,
          workerGroupId: "prisena.plugin.parquet.v1",
          selection: {
            kind: "standaloneFile",
            rootId: root.rootId, entryId: entry.entryId,
          },
        },
      });
      expect(host.commands()).toContain("acknowledge_format_job_result");
      expect(host.commands()).not.toContain("get_window_workspace_root");
      // The Open was followed on one real Tauri Channel.
      expect(callbacks).toBe(1);

      // Discovery removal forgets the Root but keeps an already-open Session.
      await inspectorApi.removeWorkspaceRoot(root.rootId);
      await expect(inspectorApi.activateWorkspaceEntry(
        root.rootId, entry.entryId, "fresh", `open.removed.${format}`,
      )).rejects.toThrow("not listed in this Window");
      expect(host.commands()).not.toContain("close_format_session");
      await inspectorApi.closeInspectionSession(activation.overview.sessionId);
    } finally {
      await inspectorApi.removeWorkspaceRoot(root.rootId);
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
  });
});

describe("Workspace discovery browser adapter", () => {
  test("keeps an explicit empty relative path for a mounted root's own entry", async () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        __TAURI_INTERNALS__: {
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
        },
      },
    });

    try {
      const page = await inspectorApi.listWorkspaceEntries("root.table");
      expect(page.items[0]).toMatchObject({
        structuralKind: "directory",
        recognition: { status: "notTarget" },
        relativeDisplayPath: "",
      });
    } finally {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
  });

  test("keeps a native child page bound to its opaque parent identity", async () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        __TAURI_INTERNALS__: {
          invoke: async () => ({
            rootId: "root.remote",
            parentEntryId: "entry.table",
            generation: 4,
            items: [],
            truncated: false,
          }),
        },
      },
    });

    try {
      await expect(
        inspectorApi.listWorkspaceEntries("root.remote", "entry.table"),
      ).resolves.toMatchObject({
        rootId: "root.remote",
        parentEntryId: "entry.table",
        generation: 4,
      });
    } finally {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
  });

  test("keeps AWS bucket-region resolution exact-revision and path-free over IPC", async () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
    const invocations: { command: string; args: Record<string, unknown> }[] = [];
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        __TAURI_INTERNALS__: {
          invoke: async (command: string, args: Record<string, unknown>) => {
            invocations.push({ command, args });
            return {
              requestId: "request.region.1",
              taskId: "task.mount.1",
              connectionId: "connection.aws",
              connectionRevision: "revision.aws.1",
              bucket: "warehouse",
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
            };
          },
        },
      },
    });

    try {
      await expect(inspectorApi.resolveAwsBucketRegion({
        connectionId: "connection.aws",
        connectionRevision: "revision.aws.1",
        bucket: "warehouse",
        requestId: "request.region.1",
        taskId: "task.mount.1",
      })).resolves.toMatchObject({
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
        args: {
          connectionId: "connection.aws",
          connectionRevision: "revision.aws.1",
          bucket: "warehouse",
          requestId: "request.region.1",
          taskId: "task.mount.1",
        },
      });
      expect(JSON.stringify(invocations)).not.toContain("endpoint");
      expect(JSON.stringify(invocations)).not.toContain("credential");
      expect(JSON.stringify(invocations)).not.toContain("path");
    } finally {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
  });

  test("requests explicit native recovery and normalizes the recovered registry", async () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
    const invocations: { command: string; args: Record<string, unknown> }[] = [];
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        __TAURI_INTERNALS__: {
          invoke: async (command: string, args: Record<string, unknown>) => {
            invocations.push({ command, args });
            return {
              status: "ready",
              registry: {
                documentRevision: 7,
                connections: [],
                mountedRoots: [],
                connectionDeletionTombstoneCount: 0,
                credentialCleanupTombstoneCount: 0,
              },
            };
          },
        },
      },
    });

    try {
      await expect(inspectorApi.recoverConnectionRegistry()).resolves.toEqual({
        status: "ready",
        registry: {
          documentRevision: 7,
          connections: [],
          mountedRoots: [],
          connectionDeletionTombstoneCount: 0,
          credentialCleanupTombstoneCount: 0,
        },
      });
      expect(invocations.at(-1)).toEqual({
        command: "recover_connection_registry",
        args: {},
      });
    } finally {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
  });

  test("keeps portable file paths native while normalizing import, export, and reset", async () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
    const invocations: Array<{ command: string; args: Record<string, unknown> }> = [];
    const registry = {
      documentRevision: 9,
      connections: [],
      mountedRoots: [],
      connectionDeletionTombstoneCount: 1,
      credentialCleanupTombstoneCount: 0,
    };
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        __TAURI_INTERNALS__: {
          invoke: async (command: string, args: Record<string, unknown>) => {
            invocations.push({ command, args });
            if (command === "export_connection_settings") {
              return { kind: "exported", documentRevision: 8 };
            }
            return { changed: true, registry };
          },
        },
      },
    });

    try {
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
    } finally {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
  });

  test("manages a non-secret Connection registry through revision-bound mutations", async () => {
    const before = await inspectorApi.getConnectionRegistry();
    expect(before.status).toBe("ready");
    if (before.status !== "ready") {
      throw new Error("Mock Connection registry should be ready");
    }

    const suffix = before.registry.documentRevision.toString(36);
    const created = await inspectorApi.applyConnectionMutation({
      kind: "createConnection",
      expectedDocumentRevision: before.registry.documentRevision,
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
      connectionId: createdConnection.connectionId,
      displayName: `Contract ${suffix}`,
      presentationOrder: 90,
      connectionRevision: createdConnection.connectionRevision,
      endpoint: {
        kind: "custom",
        baseUrl: "http://127.0.0.1:8333",
        signingRegion: "us-east-1",
        defaultBucketRegion: "us-east-1",
      },
      addressing: "pathStyle",
      transport: "httpCleartext",
      credentialBindingId: created.target.credentialBindingId,
      credentialSource: { kind: "anonymous" },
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
        bucket: "warehouse",
        prefix: "tables/orders",
        regionBinding: { kind: "connectionDefault" },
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
    await expect(inspectorApi.checkMountedRoot({
      mountId: "mount.mock.warehouse",
      connectionRevision: "revision.mock.1",
      requestId: "request.mock.mount-check.1",
      taskId: "task.mock.mount-check.1",
      rootGeneration: page.generation,
    })).resolves.toMatchObject({
      mountId: "mount.mock.warehouse",
      connectionRevision: "revision.mock.1",
      requestId: "request.mock.mount-check.1",
      taskId: "task.mock.mount-check.1",
      rootGeneration: page.generation,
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
    const first = await inspectorApi.discoverBuckets({
      connectionId: "connection.mock",
      connectionRevision: "revision.mock.1",
      requestId: "request.mock.1",
      taskId: "task.mock.1",
      pageSize: 2,
    });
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
      connectionId: "connection.mock",
      connectionRevision: "revision.mock.1",
      requestId: "request.mock.2",
      taskId: "task.mock.1",
      pageSize: 2,
      cursor: first.nextCursor,
    });
    expect(second.page.buckets).toHaveLength(2);
    expect(second.page.hasMore).toBe(false);
    expect(second.nextCursor).toBeUndefined();

    await expect(inspectorApi.discoverBuckets({
      connectionId: "connection.mock",
      connectionRevision: "revision.mock.1",
      requestId: "request.mock.3",
      taskId: "task.mock.1",
      pageSize: 2,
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

    const firstRootPage = await inspectorApi.listWorkspaceEntries(
      picked.root.rootId,
    );
    expect(firstRootPage.items.every(
      (entry) => entry.recognition.status === "checking",
    )).toBe(true);
    expect(firstRootPage.nextCursor).toBeTruthy();
    const rootRecognition = await inspectorApi.recognizeWorkspaceEntries(
      picked.root.rootId,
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

    const childPage = await inspectorApi.listWorkspaceEntries(
      picked.root.rootId,
      directory.entryId,
    );
    expect(childPage.parentEntryId).toBe(directory.entryId);
    expect(childPage.items.every(
      (entry) => entry.parentEntryId === directory.entryId,
    )).toBe(true);
    expect(childPage.items.every(
      (entry) => entry.recognition.status === "checking",
    )).toBe(true);
    const childRecognition = await inspectorApi.recognizeWorkspaceEntries(
      picked.root.rootId,
      childPage.generation,
    );

    const refreshedRootPage = await inspectorApi.listWorkspaceEntries(
      picked.root.rootId,
    );
    expect(refreshedRootPage.generation).toBeGreaterThan(firstRootPage.generation);

    const existingPrimary = await inspectorApi.activateWorkspaceEntry(
      picked.root.rootId,
      primary.entryId,
      "focusOrOpen",
      "open-request-2",
    );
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
    const firstOpen = await inspectorApi.activateWorkspaceEntry(
      picked.root.rootId,
      childCandidate.entryId,
      "focusOrOpen",
      "open-request-3",
    );
    expect(firstOpen.kind).toBe("opened");
    if (firstOpen.kind !== "opened") throw new Error("Mock open is required");

    const exactFocus = await inspectorApi.activateWorkspaceEntry(
      picked.root.rootId,
      childCandidate.entryId,
      "focusOrOpen",
      "open-request-4",
    );
    expect(exactFocus).toEqual({
      kind: "existing",
      sessionIds: [firstOpen.overview.sessionId],
      sourceRevision: firstOpen.overview.sourceRevision,
    });

    const freshOpen = await inspectorApi.activateWorkspaceEntry(
      picked.root.rootId,
      childCandidate.entryId,
      "fresh",
      "open-request-5",
    );
    expect(freshOpen.kind).toBe("opened");
    if (freshOpen.kind === "opened") {
      expect(freshOpen.overview.sessionId).not.toBe(firstOpen.overview.sessionId);
      expect(freshOpen.overview.sourceRevision).toBe(firstOpen.overview.sourceRevision);
    }

    expect(await inspectorApi.removeWorkspaceRoot(picked.root.rootId)).toBe(true);
    await expect(inspectorApi.listWorkspaceEntries(picked.root.rootId)).rejects.toThrow(
      "not open",
    );

    // Removing discovery does not close revision-bound Inspection Sessions.
    await inspectorApi.pickWorkspaceRoot();
    const afterReopen = await inspectorApi.activateWorkspaceEntry(
      picked.root.rootId,
      childCandidate.entryId,
      "focusOrOpen",
      "open-request-6",
    );
    expect(afterReopen.kind).toBe("existing");
  });
});
