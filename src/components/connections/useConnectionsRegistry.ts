import { useCallback, useEffect, useReducer, useRef } from "react";
import {
  inspectorApi,
  isTauri,
  type ConnectionMutation,
  type ConnectionMutationOutcome,
  type ConnectionProjection,
  type ConnectionRegistrySnapshot,
  type MountedRootProjection,
} from "../../api";
import { connectionCheckNoticeKey } from "./connectionCheckNotice";
import { connectCredentialVaultChanges } from "../../credentialVaultEvents";
import { connectConnectionRegistryChanges } from "../../connectionRegistryEvents";
import { connectApplicationSettingsChanges } from "../../applicationSettings";
import { useI18n } from "../../i18n";
import { errorMessage } from "../../shared/errors";
import {
  applyConnectionMutationAndRefresh,
  connectionFailureMessageKey,
  ftpsCheckFailureKey,
  ftpsTrustFailureKey,
  sftpCheckFailureKey,
  type ConnectionFailureSubject,
} from "./connectionMutations";
import { confirmableCertificate, ftpsTrustState } from "./ftpsTrust";
import { confirmableObservation, sftpTrustState } from "./sftpTrust";
import {
  connectionsReducer,
  currentHdfsRootCheck,
  discoveryOutlivedItsConnection,
  initialConnectionsState,
  readyRegistry,
  routedConnection,
  survivingRoute,
  type ConnectionsRoute,
  type ConnectionsState,
} from "./connectionsState";

export interface ConnectionsRegistry {
  state: ConnectionsState;
  registry: ConnectionRegistrySnapshot | null;
  /** The connection the current route names, or `null`. */
  connection: ConnectionProjection | null;
  actions: ConnectionsActions;
}

export interface ConnectionsActions {
  go(route: ConnectionsRoute): void;
  refresh(minimumRevision?: number): Promise<void>;
  recoverRegistry(): Promise<void>;
  applyMutation(
    mutation: ConnectionMutation,
    next: (
      snapshot: ConnectionRegistrySnapshot,
      outcome: Extract<ConnectionMutationOutcome, { kind: "applied" }>,
    ) => ConnectionsRoute,
  ): Promise<void>;
  checkConnection(subject: ConnectionProjection): Promise<void>;
  revokePrevious(subject: ConnectionProjection): Promise<void>;
  discoverBuckets(subject: ConnectionProjection, cursor?: string): Promise<void>;
  checkMountedRoot(
    mountedRoot: MountedRootProjection,
    subject: ConnectionProjection,
  ): Promise<void>;
  checkHdfsMountedRoot(
    mountedRoot: MountedRootProjection,
    subject: ConnectionProjection,
  ): Promise<void>;
  openMountedRoot(mountId: string): Promise<void>;
  /** Show the native SFTP host-key sheet for the current observation. */
  confirmSftpHostKey(subject: ConnectionProjection): Promise<void>;
  /** Dismiss the current SFTP host-key observation without trusting it. */
  clearSftpHostKeyObservation(subject: ConnectionProjection): Promise<void>;
  checkSftpMountedRoot(
    mountedRoot: MountedRootProjection,
    subject: ConnectionProjection,
  ): Promise<void>;
  /** Show the native FTPS certificate sheet for the current observation. */
  confirmFtpsCertificate(subject: ConnectionProjection): Promise<void>;
  /** Dismiss the current FTPS certificate observation without trusting it. */
  clearFtpsCertificateObservation(subject: ConnectionProjection): Promise<void>;
  checkFtpsMountedRoot(
    mountedRoot: MountedRootProjection,
    subject: ConnectionProjection,
  ): Promise<void>;
  exportSettings(): Promise<void>;
  importSettings(): Promise<void>;
  resetSettings(): Promise<void>;
}

/**
 * The Connections sidebar's registry state and every operation that changes
 * it.
 *
 * This is the seam the workspace already had and this sidebar did not: the
 * view rendered the registry *and* called the native layer *and* tracked which
 * response was still wanted, all in one component. Here the reducer owns what
 * is true, this hook owns talking to the native layer, and the view owns
 * neither.
 *
 * ## Stale responses
 *
 * Two guards, because they answer different questions:
 *
 * - `refreshSequence` — only the newest registry read may land. An older read
 *   completing later would otherwise overwrite a newer one.
 * - `activeTask` — a long operation (a check, a bucket page) is abandoned the
 *   moment the user navigates away. Without it, buckets discovered for the
 *   connection you *left* arrive and render under the one you are looking at.
 *
 * Both are refs: they are read and written inside async work that must not
 * re-run when they change, which is exactly what a ref is for.
 */
/** The protocol a mutation is about, for a refusal's words (WP11b review). */
function mutationSubject(mutation: ConnectionMutation, state: ConnectionsState): ConnectionFailureSubject | undefined {
  switch (mutation.kind) {
    case "createConnection": return "s3";
    case "createHdfsConnection": return "hdfs";
    case "createSftpConnection": return "sftp";
    case "createFtpsConnection": return "ftps";
    default: break;
  }
  const registry = readyRegistry(state);
  if (!registry) return undefined;
  if ("connectionId" in mutation) {
    return registry.connections.find((item) => item.connectionId === mutation.connectionId)?.access.protocol;
  }
  if ("mountId" in mutation) return mountSubject(mutation.mountId, state);
  return undefined;
}

/** The protocol of a mounted path's Connection. */
function mountSubject(mountId: string, state: ConnectionsState): ConnectionFailureSubject | undefined {
  const registry = readyRegistry(state);
  const mounted = registry?.mountedRoots.find((item) => item.mountId === mountId);
  return mounted
    ? registry?.connections.find((item) => item.connectionId === mounted.connectionId)?.access.protocol
    : undefined;
}

export function useConnectionsRegistry({
  canBindRootHere,
  onOpenMountedRoot,
}: {
  canBindRootHere: boolean;
  onOpenMountedRoot(
    mountId: string,
    disposition: "focusOrOpen" | "newWindow",
  ): Promise<void>;
  onFailureRaised?(): void;
}): ConnectionsRegistry {
  const { t } = useI18n();
  const [state, dispatch] = useReducer(connectionsReducer, initialConnectionsState);
  const stateRef = useRef(state);
  stateRef.current = state;
  // Stable callbacks word failures with the current catalog.
  const tRef = useRef(t);
  tRef.current = t;
  const taskSequence = useRef(0);
  const activeTask = useRef<string | null>(null);
  const refreshSequence = useRef(0);
  // Updated synchronously by real registry events, before any refresh awaits.
  // Preference-only refreshes must not cross this HDFS observation barrier.
  const hdfsRegistryBarrier = useRef(0);

  const refresh = useCallback(async (minimumRevision = 0) => {
    refreshSequence.current += 1;
    const sequence = refreshSequence.current;
    try {
      const updated = await inspectorApi.getConnectionRegistry();
      if (refreshSequence.current !== sequence) return;
      // A change notification names the revision it is about. A read that came
      // back older than that is describing the state before the change.
      if (updated.status === "ready"
        && updated.registry.documentRevision < minimumRevision) return;
      dispatch({ type: "registry/loaded", runtime: updated });
      if (updated.status !== "ready") return;

      const current = stateRef.current;
      const surviving = survivingRoute(current.route, updated.registry);
      if (surviving) dispatch({ type: "route/go", route: surviving });
      if (discoveryOutlivedItsConnection(current.discovery, updated.registry)) {
        if (current.discovery.kind !== "failed" && current.discovery.kind !== "idle") {
          if (activeTask.current === current.discovery.taskId) activeTask.current = null;
        }
        dispatch({ type: "discovery/set", discovery: { kind: "idle" } });
      }
    } catch (error) {
      if (refreshSequence.current !== sequence) return;
      dispatch({ type: "registry/unavailable", message: tRef.current(connectionFailureMessageKey(errorMessage(error))) });
    }
  }, []);

  useEffect(() => {
    void refresh();
    let disposed = false;
    const disconnectors: Array<() => void> = [];
    const registered = (disconnect: () => void) => {
      if (disposed) disconnect();
      else disconnectors.push(disconnect);
    };
    if (isTauri()) {
      void connectConnectionRegistryChanges((change) => {
        if (disposed) return;
        hdfsRegistryBarrier.current = Math.max(hdfsRegistryBarrier.current, change.documentRevision);
        dispatch({ type: "registry/changed", documentRevision: change.documentRevision });
        void refresh(change.documentRevision);
      }).then(registered).catch((error) => {
        dispatch({ type: "operation/failed", message: tRef.current(connectionFailureMessageKey(errorMessage(error))) });
      });
      // Preferences and Connections share the Settings Document Revision.
      // Refresh its projection without replacing an open draft's OCC basis or
      // abandoning a Check whose Connection Revision is still current.
      void connectApplicationSettingsChanges((view) => {
        if (disposed) return;
        const currentRevision = readyRegistry(stateRef.current)?.documentRevision;
        if (currentRevision === undefined || view.documentRevision > currentRevision) {
          void refresh(view.documentRevision);
        }
      }).then(registered).catch((error) => {
        if (!disposed) dispatch({ type: "operation/failed", message: tRef.current(connectionFailureMessageKey(errorMessage(error))) });
      });
      void connectCredentialVaultChanges((change) => {
        dispatch({ type: "credentials/changed", invalidateChecks: change.invalidateChecks });
        void refresh();
      }).then(registered).catch((error) => {
        if (!disposed) dispatch({ type: "operation/failed", message: tRef.current(connectionFailureMessageKey(errorMessage(error))) });
      });
    }
    return () => {
      disposed = true;
      // Nothing in flight may land after unmount.
      activeTask.current = null;
      refreshSequence.current += 1;
      disconnectors.forEach((disconnect) => disconnect());
    };
  }, [refresh]);

  const go = useCallback((route: ConnectionsRoute) => {
    activeTask.current = null;
    dispatch({ type: "route/go", route });
  }, []);

  /** Claims the next task token, making every older in-flight task stale. */
  const claimTask = useCallback((prefix: string) => {
    taskSequence.current += 1;
    const id = `${prefix}.${taskSequence.current}`;
    activeTask.current = id;
    return id;
  }, []);

  /**
   * A task's end: the current task finishes; one the user navigated away
   * from releases the sidebar only while it still holds it (WP10b review).
   */
  const settleTask = useCallback((task: string) => {
    dispatch(activeTask.current === task
      ? { type: "operation/finished" }
      : { type: "operation/abandoned", owner: task });
  }, []);

  const applyMutation = useCallback<ConnectionsActions["applyMutation"]>(
    async (mutation, next) => {
      dispatch({ type: "operation/started", operation: `mutation:${mutation.kind}` });
      try {
        const result = await applyConnectionMutationAndRefresh(mutation);
        if (result.kind === "failed") {
          if (result.runtime) {
            dispatch({ type: "registry/loaded", runtime: result.runtime });
          }
          dispatch({
            type: "operation/failed",
            message: t(connectionFailureMessageKey(result.message, mutationSubject(mutation, stateRef.current))),
          });
          return;
        }
        const { outcome } = result;
        if (outcome.kind === "nativeStaticCredentialHandoffRequired") {
          dispatch({ type: "notice/shown", message: t("connections.nativeHandoffUnavailable") });
          return;
        }
        if (outcome.kind === "nativeStaticCredentialCanceled") {
          dispatch({ type: "notice/shown", message: t("connections.nativeHandoffCanceled") });
          return;
        }
        const updated = result.runtime;
        if (!updated) return;
        dispatch({ type: "registry/loaded", runtime: updated });
        if (updated.status !== "ready") return;
        dispatch({ type: "route/go", route: next(updated.registry, outcome) });
        dispatch({
          type: "notice/shown",
          message: outcome.changed ? t("connections.saved") : t("connections.noChanges"),
        });
      } finally {
        dispatch({ type: "operation/finished" });
      }
    },
    [t],
  );

  const recoverRegistry = useCallback(async () => {
    dispatch({ type: "operation/started", operation: "recover-registry" });
    try {
      const updated = await inspectorApi.recoverConnectionRegistry();
      dispatch({ type: "registry/loaded", runtime: updated });
      if (updated.status === "ready") {
        dispatch({ type: "notice/shown", message: t("connections.recovered") });
      }
    } catch (error) {
      dispatch({ type: "operation/failed", message: t(connectionFailureMessageKey(errorMessage(error))) });
      void refresh();
      return;
    }
    dispatch({ type: "operation/finished" });
  }, [refresh, t]);

  const checkConnection = useCallback(async (subject: ConnectionProjection) => {
    const requestId = claimTask("connection-check");
    dispatch({ type: "operation/started", operation: `check:${subject.connectionId}`, owner: requestId });
    try {
      if (subject.access.protocol === "hdfs") {
        const response = await inspectorApi.checkHdfsConnection({
          connectionId: subject.connectionId, connectionRevision: subject.connectionRevision, requestId,
        }, subject.access.config);
        if (activeTask.current !== response.requestId) {
          dispatch({ type: "operation/abandoned", owner: requestId });
          return;
        }
        // A registry event may arrive after native publication but before this
        // reply. Neither the proof nor its notice describes the replacement.
        const current = readyRegistry(stateRef.current)?.connections.find(
          (connection) => connection.connectionId === response.connectionId,
        );
        if (current?.access.protocol !== "hdfs"
          || current.connectionRevision !== response.connectionRevision) {
          settleTask(requestId);
          return;
        }
        dispatch({ type: "check/recorded", connectionId: subject.connectionId, record: {
          revision: response.connectionRevision,
          availability: response.outcome.kind === "succeeded" ? "ready" : "unavailable",
          hdfs: response,
        } });
        // HDFS facts render only through the Revision-bound result panel/list.
        // A global notice would survive a later registry replacement.
        settleTask(requestId);
        return;
      }
      const response = await inspectorApi.checkConnection({
        connectionId: subject.connectionId,
        connectionRevision: subject.connectionRevision,
        requestId,
      });
      if (activeTask.current !== response.requestId) {
        dispatch({ type: "operation/abandoned", owner: requestId });
        return;
      }
      dispatch({
        type: "check/recorded",
        connectionId: subject.connectionId,
        record: {
          revision: subject.connectionRevision,
          availability: response.outcome.availability,
        },
      });
      dispatch({
        type: "notice/shown",
        message: t(connectionCheckNoticeKey(response.outcome.availability, subject.access.protocol)),
      });
    } catch (error) {
      if (activeTask.current === requestId) {
        dispatch({ type: "operation/failed", message: t(connectionFailureMessageKey(errorMessage(error), subject.access.protocol)) });
        return;
      }
    }
    settleTask(requestId);
  }, [claimTask, settleTask, t]);

  const revokePrevious = useCallback(async (subject: ConnectionProjection) => {
    const requestId = claimTask("connection-revoke");
    dispatch({ type: "operation/started", operation: `revoke:${subject.connectionId}`, keepNotice: true, owner: requestId });
    try {
      const response = await inspectorApi.revokePreviousConnectionRevisions({
        connectionId: subject.connectionId,
        currentConnectionRevision: subject.connectionRevision,
        requestId,
      });
      if (activeTask.current !== response.requestId) {
        dispatch({ type: "operation/abandoned", owner: requestId });
        return;
      }
      dispatch({
        type: "notice/shown",
        message: t("connections.revoked", {
          count: response.outcome.revokedRevisionCount,
        }),
      });
    } catch (error) {
      if (activeTask.current === requestId) {
        dispatch({ type: "operation/failed", message: t(connectionFailureMessageKey(errorMessage(error), subject.access.protocol)) });
        return;
      }
    }
    settleTask(requestId);
  }, [claimTask, settleTask, t]);

  const discoverBuckets = useCallback(async (
    subject: ConnectionProjection,
    cursor?: string,
  ) => {
    const discovery = stateRef.current.discovery;
    // A cursor continues a listing already on screen — but only if that
    // listing is the same connection at the same revision.
    const continuing = cursor !== undefined
      && (discovery.kind === "available" || discovery.kind === "loading")
      && discovery.connectionId === subject.connectionId
      && discovery.connectionRevision === subject.connectionRevision;
    taskSequence.current += 1;
    const requestId = `bucket-discovery.${taskSequence.current}`;
    const taskId = continuing
      ? discovery.taskId
      : `bucket-task.${taskSequence.current}`;
    const retained = continuing ? discovery.buckets : [];
    activeTask.current = taskId;
    dispatch({
      type: "discovery/set",
      discovery: {
        kind: "loading",
        taskId,
        connectionId: subject.connectionId,
        connectionRevision: subject.connectionRevision,
        buckets: retained,
        ...(cursor ? { nextCursor: cursor } : {}),
      },
    });
    try {
      const response = await inspectorApi.discoverBuckets({
        connectionId: subject.connectionId,
        connectionRevision: subject.connectionRevision,
        requestId,
        taskId,
        pageSize: 100,
        ...(cursor ? { cursor } : {}),
      });
      if (activeTask.current !== taskId
        || response.page.connectionRevision !== subject.connectionRevision) return;
      dispatch({
        type: "discovery/set",
        discovery: {
          kind: "available",
          taskId,
          connectionId: subject.connectionId,
          connectionRevision: subject.connectionRevision,
          buckets: [...retained, ...response.page.buckets],
          ...(response.nextCursor ? { nextCursor: response.nextCursor } : {}),
        },
      });
    } catch (error) {
      if (activeTask.current !== taskId) return;
      dispatch({
        type: "discovery/set",
        discovery: { kind: "failed", message: errorMessage(error) },
      });
    }
  }, []);

  const checkMountedRoot = useCallback(async (
    mountedRoot: MountedRootProjection,
    subject: ConnectionProjection,
  ) => {
    taskSequence.current += 1;
    const requestId = `mounted-root-check.${taskSequence.current}`;
    const taskId = `mounted-root-task.${taskSequence.current}`;
    activeTask.current = taskId;
    dispatch({ type: "operation/started", operation: `root-check:${mountedRoot.mountId}`, keepNotice: true, owner: taskId });
    try {
      const response = await inspectorApi.checkMountedRoot({
        mountId: mountedRoot.mountId,
        connectionRevision: subject.connectionRevision,
        requestId,
        taskId,
      });
      if (activeTask.current !== response.taskId) {
        dispatch({ type: "operation/abandoned", owner: taskId });
        return;
      }
      dispatch({
        type: "root-check/recorded",
        mountId: mountedRoot.mountId,
        label: t("connections.rootAvailable"),
      });
    } catch (error) {
      if (activeTask.current === taskId) {
        dispatch({ type: "operation/failed", message: errorMessage(error) });
        return;
      }
    }
    settleTask(taskId);
  }, [settleTask, t]);

  const openMountedRoot = useCallback(async (mountId: string) => {
    dispatch({ type: "operation/started", operation: `open:${mountId}`, keepNotice: true });
    try {
      await onOpenMountedRoot(
        mountId,
        canBindRootHere ? "focusOrOpen" : "newWindow",
      );
      dispatch({
        type: "notice/shown",
        message: canBindRootHere
          ? t("connections.openRequestedHere")
          : t("connections.openRequestedWindow"),
      });
    } catch (error) {
      dispatch({
        type: "operation/failed",
        message: t(connectionFailureMessageKey(errorMessage(error), mountSubject(mountId, stateRef.current))),
      });
      return;
    }
    dispatch({ type: "operation/finished" });
  }, [canBindRootHere, onOpenMountedRoot, t]);

  const confirmSftpHostKey = useCallback(async (subject: ConnectionProjection) => {
    const registry = readyRegistry(stateRef.current);
    const observation = confirmableObservation(sftpTrustState(subject));
    if (!registry || !observation) return;
    dispatch({ type: "operation/started", operation: `trust:${subject.connectionId}` });
    try {
      const outcome = await inspectorApi.confirmSftpHostKey({
        expectedDocumentRevision: registry.documentRevision,
        connectionId: subject.connectionId,
        observationId: observation.observationId,
      });
      dispatch({
        type: "notice/shown",
        message: t(outcome.kind === "confirmed"
          ? "connections.sftp.trust.confirmedNotice"
          : "connections.sftp.trust.canceledNotice"),
      });
    } catch (error) {
      dispatch({ type: "operation/failed", message: t(connectionFailureMessageKey(errorMessage(error), subject.access.protocol)) });
      void refresh();
      return;
    }
    await refresh();
    dispatch({ type: "operation/finished" });
  }, [refresh, t]);

  const clearSftpHostKeyObservation = useCallback(async (subject: ConnectionProjection) => {
    const observation = subject.hostKeyObservation;
    if (!observation) return;
    dispatch({ type: "operation/started", operation: `trust-clear:${subject.connectionId}` });
    try {
      await inspectorApi.clearSftpHostKeyObservation({
        connectionId: subject.connectionId,
        observationId: observation.observationId,
      });
      dispatch({ type: "notice/shown", message: t("connections.sftp.trust.clearedNotice") });
    } catch (error) {
      dispatch({ type: "operation/failed", message: t(connectionFailureMessageKey(errorMessage(error), subject.access.protocol)) });
      void refresh();
      return;
    }
    await refresh();
    dispatch({ type: "operation/finished" });
  }, [refresh, t]);

  const checkSftpMountedRoot = useCallback(async (
    mountedRoot: MountedRootProjection,
    subject: ConnectionProjection,
  ) => {
    const requestId = claimTask("sftp-mounted-root-check");
    dispatch({ type: "operation/started", operation: `root-check:${mountedRoot.mountId}`, keepNotice: true, owner: requestId });
    try {
      const response = await inspectorApi.checkSftpMountedRoot({
        mountId: mountedRoot.mountId,
        connectionRevision: subject.connectionRevision,
        requestId,
      });
      if (activeTask.current !== response.requestId) {
        dispatch({ type: "operation/abandoned", owner: requestId });
        return;
      }
      dispatch({
        type: "sftp-root-check/recorded",
        mountId: mountedRoot.mountId,
        record: {
          connectionRevision: response.connectionRevision,
          trustEpoch: response.trustEpoch,
          absolutePath: response.absolutePath,
          outcome: response.outcome,
        },
      });
    } catch (error) {
      if (activeTask.current === requestId) {
        dispatch({ type: "operation/failed", message: t(sftpCheckFailureKey(errorMessage(error))) });
        return;
      }
    }
    const current = activeTask.current === requestId;
    settleTask(requestId);
    // A first-contact or changed key it observed is now in the registry.
    if (current) void refresh();
  }, [claimTask, refresh, settleTask, t]);

  const checkHdfsMountedRoot = useCallback(async (
    mountedRoot: MountedRootProjection,
    subject: ConnectionProjection,
  ) => {
    if (mountedRoot.root.protocol !== "hdfs" || subject.access.protocol !== "hdfs") return;
    const requestId = claimTask("hdfs-mounted-root-check");
    const registryRevision = readyRegistry(stateRef.current)?.documentRevision ?? 0;
    dispatch({ type: "operation/started", operation: `root-check:${mountedRoot.mountId}`, keepNotice: true, owner: requestId });
    try {
      const response = await inspectorApi.checkHdfsMountedRoot({
        mountId: mountedRoot.mountId, connectionRevision: subject.connectionRevision, requestId,
      }, mountedRoot.root.config.absolutePath);
      if (activeTask.current !== response.requestId) {
        dispatch({ type: "operation/abandoned", owner: requestId });
        return;
      }
      const current = readyRegistry(stateRef.current);
      const connection = current?.connections.find((item) => item.connectionId === subject.connectionId);
      const mount = current?.mountedRoots.find((item) => item.mountId === response.mountId);
      if (registryRevision >= hdfsRegistryBarrier.current && connection && mount && currentHdfsRootCheck(response, connection, mount)) {
        dispatch({ type: "hdfs-root-check/recorded", mountId: response.mountId, record: response, registryRevision });
      }
    } catch (error) {
      if (activeTask.current === requestId) {
        dispatch({ type: "operation/failed", message: t(connectionFailureMessageKey(errorMessage(error))) });
      }
    }
    settleTask(requestId);
  }, [claimTask, settleTask, t]);

  const confirmFtpsCertificate = useCallback(async (subject: ConnectionProjection) => {
    const registry = readyRegistry(stateRef.current);
    const observation = confirmableCertificate(ftpsTrustState(subject));
    if (!registry || !observation) return;
    dispatch({ type: "operation/started", operation: `trust:${subject.connectionId}` });
    try {
      const outcome = await inspectorApi.confirmFtpsCertificate({
        expectedDocumentRevision: registry.documentRevision,
        connectionId: subject.connectionId,
        observationId: observation.observationId,
      });
      dispatch({
        type: "notice/shown",
        message: t(outcome.kind === "confirmed"
          ? "connections.ftp.trust.confirmedNotice"
          : "connections.ftp.trust.canceledNotice"),
      });
    } catch (error) {
      dispatch({ type: "operation/failed", message: t(ftpsTrustFailureKey(errorMessage(error))) });
      void refresh();
      return;
    }
    await refresh();
    dispatch({ type: "operation/finished" });
  }, [refresh, t]);

  const clearFtpsCertificateObservation = useCallback(async (subject: ConnectionProjection) => {
    const observation = subject.certificateObservation;
    if (!observation) return;
    dispatch({ type: "operation/started", operation: `trust-clear:${subject.connectionId}` });
    try {
      await inspectorApi.clearFtpsCertificateObservation({
        connectionId: subject.connectionId,
        observationId: observation.observationId,
      });
      dispatch({ type: "notice/shown", message: t("connections.ftp.trust.clearedNotice") });
    } catch (error) {
      dispatch({ type: "operation/failed", message: t(ftpsTrustFailureKey(errorMessage(error))) });
      void refresh();
      return;
    }
    await refresh();
    dispatch({ type: "operation/finished" });
  }, [refresh, t]);

  const checkFtpsMountedRoot = useCallback(async (
    mountedRoot: MountedRootProjection,
    subject: ConnectionProjection,
  ) => {
    const requestId = claimTask("ftps-mounted-root-check");
    dispatch({ type: "operation/started", operation: `root-check:${mountedRoot.mountId}`, keepNotice: true, owner: requestId });
    try {
      const response = await inspectorApi.checkFtpsMountedRoot({
        mountId: mountedRoot.mountId,
        connectionRevision: subject.connectionRevision,
        requestId,
      });
      if (activeTask.current !== response.requestId) {
        dispatch({ type: "operation/abandoned", owner: requestId });
        return;
      }
      dispatch({
        type: "ftps-root-check/recorded",
        mountId: mountedRoot.mountId,
        record: {
          connectionRevision: response.connectionRevision,
          trustEpoch: response.trustEpoch,
          absolutePath: response.absolutePath,
          outcome: response.outcome,
        },
      });
    } catch (error) {
      if (activeTask.current === requestId) {
        dispatch({ type: "operation/failed", message: t(ftpsCheckFailureKey(errorMessage(error))) });
        return;
      }
    }
    const current = activeTask.current === requestId;
    settleTask(requestId);
    // A first-contact or changed certificate it observed is now in the registry.
    if (current) void refresh();
  }, [claimTask, refresh, settleTask, t]);

  const exportSettings = useCallback(async () => {
    dispatch({ type: "operation/started", operation: "export-settings" });
    try {
      const result = await inspectorApi.exportConnectionSettings();
      dispatch({
        type: "notice/shown",
        message: result.kind === "canceled"
          ? t("connections.exportCanceled")
          : t("connections.exported", { revision: result.documentRevision }),
      });
    } catch (error) {
      dispatch({ type: "operation/failed", message: t(connectionFailureMessageKey(errorMessage(error))) });
      return;
    }
    dispatch({ type: "operation/finished" });
  }, [t]);

  const importSettings = useCallback(async () => {
    const registry = readyRegistry(stateRef.current);
    if (!registry) return;
    dispatch({ type: "operation/started", operation: "import-settings" });
    try {
      const result = await inspectorApi.importConnectionSettings(
        registry.documentRevision,
      );
      if (result === null) {
        dispatch({ type: "notice/shown", message: t("connections.importCanceled") });
      } else {
        dispatch({
          type: "registry/replaced",
          registry: result.registry,
          route: { kind: "settings" },
        });
        dispatch({
          type: "notice/shown",
          message: t("connections.imported", {
            count: result.registry.connections.length,
          }),
        });
      }
    } catch (error) {
      dispatch({ type: "operation/failed", message: t(connectionFailureMessageKey(errorMessage(error))) });
      void refresh();
      return;
    }
    dispatch({ type: "operation/finished" });
  }, [refresh, t]);

  const resetSettings = useCallback(async () => {
    const registry = readyRegistry(stateRef.current);
    if (!registry) return;
    dispatch({ type: "operation/started", operation: "reset-settings" });
    try {
      const result = await inspectorApi.resetApplicationSettings(
        registry.documentRevision,
      );
      dispatch({
        type: "registry/replaced",
        registry: result.registry,
        route: { kind: "list" },
      });
      dispatch({
        type: "notice/shown",
        message: result.changed
          ? t("connections.resetComplete")
          : t("connections.noChanges"),
      });
    } catch (error) {
      dispatch({ type: "operation/failed", message: t(connectionFailureMessageKey(errorMessage(error))) });
      void refresh();
      return;
    }
    dispatch({ type: "operation/finished" });
  }, [refresh, t]);

  return {
    state,
    registry: readyRegistry(state),
    connection: routedConnection(state),
    actions: {
      go,
      refresh,
      recoverRegistry,
      applyMutation,
      checkConnection,
      revokePrevious,
      discoverBuckets,
      checkMountedRoot,
      checkHdfsMountedRoot,
      openMountedRoot,
      confirmSftpHostKey,
      clearSftpHostKeyObservation,
      checkSftpMountedRoot,
      confirmFtpsCertificate,
      clearFtpsCertificateObservation,
      checkFtpsMountedRoot,
      exportSettings,
      importSettings,
      resetSettings,
    },
  };
}
