import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type FormEvent,
} from "react";
import {
  inspectorApi,
  isTauri,
  type BucketCandidate,
  type ConnectionAddressing,
  type ConnectionAvailability,
  type ConnectionEndpoint,
  type ConnectionMutation,
  type ConnectionMutationOutcome,
  type ConnectionProjection,
  type ConnectionRegistryRuntime,
  type ConnectionRegistrySnapshot,
  type ConnectionTransport,
  type CredentialSource,
  type MountedRootProjection,
  type MountedRootRegionBinding,
} from "../api";
import { connectConnectionRegistryChanges } from "../connectionRegistryEvents";
import { useI18n } from "../i18n";
import { errorMessage } from "../shared/errors";
import { Spinner } from "./primitives/Spinner";
import { WorkbenchIcon } from "./primitives/WorkbenchIcon";

type ConnectionsRoute =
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

interface ConnectionsSidebarProps {
  canBindRootHere: boolean;
  opening: boolean;
  onOpenMountedRoot(
    mountId: string,
    disposition: "focusOrOpen" | "newWindow",
  ): Promise<void>;
}

type ConnectionMutationApi = Pick<
  typeof inspectorApi,
  "applyConnectionMutation" | "getConnectionRegistry"
>;

export type ConnectionMutationRefreshResult =
  | {
      kind: "completed";
      outcome: ConnectionMutationOutcome;
      runtime: ConnectionRegistryRuntime | null;
    }
  | {
      kind: "failed";
      message: string;
      runtime: ConnectionRegistryRuntime | null;
    };

export async function applyConnectionMutationAndRefresh(
  mutation: ConnectionMutation,
  api: ConnectionMutationApi = inspectorApi,
): Promise<ConnectionMutationRefreshResult> {
  try {
    const outcome = await api.applyConnectionMutation(mutation);
    const runtime = outcome.kind === "applied"
      ? await api.getConnectionRegistry()
      : null;
    return { kind: "completed", outcome, runtime };
  } catch (error) {
    let runtime: ConnectionRegistryRuntime | null = null;
    try {
      runtime = await api.getConnectionRegistry();
    } catch {
      // The original mutation failure remains authoritative and visible.
    }
    return { kind: "failed", message: errorMessage(error), runtime };
  }
}

export type ConnectionMutationFailureKey =
  | "connections.keychainSigningRequired"
  | "connections.keychainLocked"
  | "connections.keychainBindingConflict"
  | "connections.keychainMisconfigured"
  | "connections.keychainUnavailable"
  | "connections.keychainCredentialInvalid"
  | "connections.keychainSheetUnavailable"
  | "connections.keychainCompensationFailed"
  | "connections.connectionMutationFailed";

export function connectionMutationFailureKey(
  message: string,
): ConnectionMutationFailureKey | null {
  switch (message) {
    case "keychainSigningRequired": return "connections.keychainSigningRequired";
    case "keychainLocked": return "connections.keychainLocked";
    case "keychainBindingConflict": return "connections.keychainBindingConflict";
    case "keychainMisconfigured": return "connections.keychainMisconfigured";
    case "keychainUnavailable": return "connections.keychainUnavailable";
    case "keychainCredentialInvalid": return "connections.keychainCredentialInvalid";
    case "keychainSheetUnavailable": return "connections.keychainSheetUnavailable";
    case "keychainCompensationFailed": return "connections.keychainCompensationFailed";
    case "connectionMutationFailed": return "connections.connectionMutationFailed";
    default: return null;
  }
}

/**
 * Application-wide access management projected into one Window's Primary
 * Sidebar. Secrets never enter this module: Keychain-static selection only
 * asks the native authority to begin its owner-Window secure handoff.
 */
export function ConnectionsSidebar({
  canBindRootHere,
  opening,
  onOpenMountedRoot,
}: ConnectionsSidebarProps) {
  const { t } = useI18n();
  const [runtime, setRuntime] = useState<ConnectionRegistryRuntime | null>(null);
  const [route, setRoute] = useState<ConnectionsRoute>({ kind: "list" });
  const [busy, setBusy] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const failureRef = useRef<HTMLDivElement>(null);
  const [checks, setChecks] = useState<Record<string, {
    revision: string;
    availability: ConnectionAvailability;
  }>>({});
  const [rootChecks, setRootChecks] = useState<Record<string, string>>({});
  const [discovery, setDiscovery] = useState<DiscoveryState>({ kind: "idle" });
  const taskSequence = useRef(0);
  const activeTask = useRef<string | null>(null);
  const refreshSequence = useRef(0);

  const refresh = useCallback(async (minimumRevision = 0) => {
    refreshSequence.current += 1;
    const sequence = refreshSequence.current;
    try {
      setFailure(null);
      const updated = await inspectorApi.getConnectionRegistry();
      if (refreshSequence.current !== sequence) return;
      if (updated.status === "ready"
        && updated.registry.documentRevision < minimumRevision) return;
      setRuntime((current) => current?.status === "ready"
          && updated.status === "ready"
          && current.registry.documentRevision > updated.registry.documentRevision
        ? current
        : updated);
      if (updated.status === "ready") {
        const connectionIds = new Set(
          updated.registry.connections.map((item) => item.connectionId),
        );
        const mountIds = new Set(
          updated.registry.mountedRoots.map((item) => item.mountId),
        );
        setRoute((current) => {
          if ("connectionId" in current
            && !connectionIds.has(current.connectionId)) return { kind: "list" };
          if (current.kind === "mount" && current.mountId
            && !mountIds.has(current.mountId)) {
            return { kind: "detail", connectionId: current.connectionId };
          }
          if (current.kind === "forget" && !mountIds.has(current.mountId)) {
            return { kind: "detail", connectionId: current.connectionId };
          }
          return current;
        });
        setDiscovery((current) => {
          if (current.kind !== "loading" && current.kind !== "available") return current;
          const owner = updated.registry.connections.find(
            (item) => item.connectionId === current.connectionId,
          );
          if (owner?.connectionRevision === current.connectionRevision) return current;
          if (activeTask.current === current.taskId) activeTask.current = null;
          return { kind: "idle" };
        });
      }
    } catch (error) {
      if (refreshSequence.current !== sequence) return;
      setFailure(errorMessage(error));
      setRuntime({ status: "unavailable" });
    }
  }, []);

  useEffect(() => {
    void refresh();
    let disconnect: (() => void) | null = null;
    if (isTauri()) {
      void connectConnectionRegistryChanges((change) => {
        void refresh(change.documentRevision);
      }).then((registeredDisconnect) => {
        disconnect = registeredDisconnect;
      }).catch((error) => {
        setFailure(errorMessage(error));
      });
    }
    return () => {
      activeTask.current = null;
      refreshSequence.current += 1;
      disconnect?.();
    };
  }, [refresh]);

  const registry = runtime?.status === "ready" ? runtime.registry : null;
  const connection = registry && "connectionId" in route
    ? registry.connections.find((item) => item.connectionId === route.connectionId) ?? null
    : null;

  const go = (next: ConnectionsRoute) => {
    activeTask.current = null;
    setDiscovery({ kind: "idle" });
    setFailure(null);
    setNotice(null);
    setRoute(next);
  };

  const applyMutation = async (
    mutation: ConnectionMutation,
    next: (
      snapshot: ConnectionRegistrySnapshot,
      outcome: Extract<ConnectionMutationOutcome, { kind: "applied" }>,
    ) => ConnectionsRoute,
  ) => {
    const operation = `mutation:${mutation.kind}`;
    setBusy(operation);
    setFailure(null);
    setNotice(null);
    try {
      const result = await applyConnectionMutationAndRefresh(mutation);
      if (result.kind === "failed") {
        if (result.runtime) setRuntime(result.runtime);
        const failureKey = connectionMutationFailureKey(result.message);
        setFailure(failureKey ? t(failureKey) : result.message);
        requestAnimationFrame(() => failureRef.current?.focus());
        return;
      }
      const { outcome } = result;
      if (outcome.kind === "nativeStaticCredentialHandoffRequired") {
        setNotice(t("connections.nativeHandoffUnavailable"));
        return;
      }
      if (outcome.kind === "nativeStaticCredentialCanceled") {
        setNotice(t("connections.nativeHandoffCanceled"));
        return;
      }
      const updated = result.runtime;
      if (!updated) return;
      setRuntime(updated);
      if (updated.status === "ready") {
        setRoute(next(updated.registry, outcome));
        setNotice(outcome.changed
          ? t("connections.saved")
          : t("connections.noChanges"));
      }
    } finally {
      setBusy(null);
    }
  };

  const recoverRegistry = async () => {
    setBusy("recover-registry");
    setFailure(null);
    setNotice(null);
    try {
      const updated = await inspectorApi.recoverConnectionRegistry();
      setRuntime(updated);
      if (updated.status === "ready") {
        setNotice(t("connections.recovered"));
      }
    } catch (error) {
      setFailure(errorMessage(error));
      void refresh();
    } finally {
      setBusy(null);
    }
  };

  const checkConnection = async (subject: ConnectionProjection) => {
    taskSequence.current += 1;
    const requestId = `connection-check.${taskSequence.current}`;
    activeTask.current = requestId;
    setBusy(`check:${subject.connectionId}`);
    setFailure(null);
    try {
      const response = await inspectorApi.checkConnection({
        connectionId: subject.connectionId,
        connectionRevision: subject.connectionRevision,
        requestId,
      });
      if (activeTask.current !== response.requestId) return;
      setChecks((current) => ({
        ...current,
        [subject.connectionId]: {
          revision: subject.connectionRevision,
          availability: response.outcome.availability,
        },
      }));
      setNotice(t("connections.checkLocalOnly"));
    } catch (error) {
      if (activeTask.current === requestId) setFailure(errorMessage(error));
    } finally {
      if (activeTask.current === requestId) setBusy(null);
    }
  };

  const revokePrevious = async (subject: ConnectionProjection) => {
    taskSequence.current += 1;
    const requestId = `connection-revoke.${taskSequence.current}`;
    activeTask.current = requestId;
    setBusy(`revoke:${subject.connectionId}`);
    setFailure(null);
    try {
      const response = await inspectorApi.revokePreviousConnectionRevisions({
        connectionId: subject.connectionId,
        currentConnectionRevision: subject.connectionRevision,
        requestId,
      });
      if (activeTask.current !== response.requestId) return;
      setNotice(t("connections.revoked", {
        count: response.outcome.revokedRevisionCount,
      }));
    } catch (error) {
      if (activeTask.current === requestId) setFailure(errorMessage(error));
    } finally {
      if (activeTask.current === requestId) setBusy(null);
    }
  };

  const discoverBuckets = async (
    subject: ConnectionProjection,
    cursor?: string,
  ) => {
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
    setFailure(null);
    setDiscovery({
      kind: "loading",
      taskId,
      connectionId: subject.connectionId,
      connectionRevision: subject.connectionRevision,
      buckets: retained,
      ...(cursor ? { nextCursor: cursor } : {}),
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
      setDiscovery({
        kind: "available",
        taskId,
        connectionId: subject.connectionId,
        connectionRevision: subject.connectionRevision,
        buckets: [...retained, ...response.page.buckets],
        ...(response.nextCursor ? { nextCursor: response.nextCursor } : {}),
      });
    } catch (error) {
      if (activeTask.current !== taskId) return;
      setDiscovery({ kind: "failed", message: errorMessage(error) });
    }
  };

  const checkMountedRoot = async (
    mountedRoot: MountedRootProjection,
    subject: ConnectionProjection,
  ) => {
    taskSequence.current += 1;
    const requestId = `mounted-root-check.${taskSequence.current}`;
    const taskId = `mounted-root-task.${taskSequence.current}`;
    activeTask.current = taskId;
    setBusy(`root-check:${mountedRoot.mountId}`);
    setFailure(null);
    try {
      const response = await inspectorApi.checkMountedRoot({
        mountId: mountedRoot.mountId,
        connectionRevision: subject.connectionRevision,
        requestId,
        taskId,
      });
      if (activeTask.current !== response.taskId) return;
      setRootChecks((current) => ({
        ...current,
        [mountedRoot.mountId]: t("connections.rootAvailable"),
      }));
    } catch (error) {
      if (activeTask.current === taskId) setFailure(errorMessage(error));
    } finally {
      if (activeTask.current === taskId) setBusy(null);
    }
  };

  const openMountedRoot = async (mountId: string) => {
    setBusy(`open:${mountId}`);
    setFailure(null);
    try {
      await onOpenMountedRoot(
        mountId,
        canBindRootHere ? "focusOrOpen" : "newWindow",
      );
      setNotice(canBindRootHere
        ? t("connections.openRequestedHere")
        : t("connections.openRequestedWindow"));
    } catch (error) {
      setFailure(errorMessage(error));
    } finally {
      setBusy(null);
    }
  };

  const exportSettings = async () => {
    setBusy("export-settings");
    setFailure(null);
    setNotice(null);
    try {
      const result = await inspectorApi.exportConnectionSettings();
      setNotice(result.kind === "canceled"
        ? t("connections.exportCanceled")
        : t("connections.exported", { revision: result.documentRevision }));
    } catch (error) {
      setFailure(errorMessage(error));
    } finally {
      setBusy(null);
    }
  };

  const importSettings = async () => {
    if (!registry) return;
    setBusy("import-settings");
    setFailure(null);
    setNotice(null);
    try {
      const result = await inspectorApi.importConnectionSettings(
        registry.documentRevision,
      );
      if (result === null) {
        setNotice(t("connections.importCanceled"));
        return;
      }
      setRuntime({ status: "ready", registry: result.registry });
      setRoute({ kind: "settings" });
      setChecks({});
      setRootChecks({});
      setDiscovery({ kind: "idle" });
      setNotice(t("connections.imported", {
        count: result.registry.connections.length,
      }));
    } catch (error) {
      setFailure(errorMessage(error));
      void refresh();
    } finally {
      setBusy(null);
    }
  };

  const resetSettings = async () => {
    if (!registry) return;
    setBusy("reset-settings");
    setFailure(null);
    setNotice(null);
    try {
      const result = await inspectorApi.resetApplicationSettings(
        registry.documentRevision,
      );
      setRuntime({ status: "ready", registry: result.registry });
      setRoute({ kind: "list" });
      setChecks({});
      setRootChecks({});
      setDiscovery({ kind: "idle" });
      setNotice(result.changed
        ? t("connections.resetComplete")
        : t("connections.noChanges"));
    } catch (error) {
      setFailure(errorMessage(error));
      void refresh();
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="connections-sidebar">
      <header className="connections-sidebar__header">
        <div>
          <span>{t("connections.kicker")}</span>
          <h2>{t("connections.title")}</h2>
        </div>
        <div className="connections-sidebar__header-actions">
          <button
            type="button"
            aria-label={t("connections.refresh")}
            title={t("connections.refresh")}
            disabled={busy !== null}
            onClick={() => void refresh()}
          >
            <WorkbenchIcon name="refresh" />
          </button>
          {registry && (
            <button
              type="button"
              aria-label={t("connections.portableSettings")}
              title={t("connections.portableSettings")}
              disabled={busy !== null}
              onClick={() => go({ kind: "settings" })}
            >
              <WorkbenchIcon name="more" />
            </button>
          )}
          {registry && (
            <button
              type="button"
              aria-label={t("connections.new")}
              title={t("connections.new")}
              disabled={busy !== null || registry.connections.length >= 256}
              onClick={() => go({ kind: "create" })}
            >
              <span aria-hidden="true">＋</span>
            </button>
          )}
        </div>
      </header>

      <div className="connections-sidebar__body">
        {failure && (
          <div
            ref={failureRef}
            className="connections-sidebar__notice is-error"
            role="alert"
            tabIndex={-1}
          >
            <strong>{t("connections.operationFailed")}</strong>
            <span>{failure}</span>
          </div>
        )}
        {notice && (
          <div className="connections-sidebar__notice">
            <span>{notice}</span>
          </div>
        )}
        {runtime === null && (
          <div className="connections-sidebar__state">
            <Spinner />
            <span>{t("connections.loading")}</span>
          </div>
        )}
        {runtime && runtime.status !== "ready" && (
          <RegistryUnavailable
            runtime={runtime}
            busy={busy !== null}
            onRecover={recoverRegistry}
            onRetry={refresh}
          />
        )}
        {registry && route.kind === "list" && (
          <ConnectionList
            registry={registry}
            checks={checks}
            busy={busy}
            onOpen={(connectionId) => go({ kind: "detail", connectionId })}
            onCreate={() => go({ kind: "create" })}
          />
        )}
        {registry && route.kind === "settings" && (
          <RegistrySettings
            busy={busy !== null}
            onBack={() => go({ kind: "list" })}
            onExport={() => void exportSettings()}
            onImport={() => void importSettings()}
            onReset={() => go({ kind: "reset" })}
          />
        )}
        {registry && route.kind === "reset" && (
          <InlineConfirmation
            title={t("connections.resetConfirmTitle")}
            message={t("connections.resetConfirmMessage")}
            confirmLabel={t("connections.resetAll")}
            busy={busy !== null}
            onCancel={() => go({ kind: "settings" })}
            onConfirm={() => void resetSettings()}
          />
        )}
        {registry && route.kind === "create" && (
          <ConnectionAccessForm
            mode="create"
            busy={busy !== null}
            onCancel={() => go({ kind: "list" })}
            onSubmit={(draft) => void applyMutation({
              kind: "createConnection",
              expectedDocumentRevision: registry.documentRevision,
              displayName: draft.displayName,
              presentationOrder: registry.connections.length,
              endpoint: draft.endpoint,
              addressing: draft.addressing,
              transport: draft.transport,
              credentialSource: draft.credentialSource,
            }, (_snapshot, outcome) => {
              return outcome.target.kind === "connection"
                ? { kind: "detail", connectionId: outcome.target.connectionId }
                : { kind: "list" };
            })}
          />
        )}
        {registry && connection && route.kind === "detail" && (
          <ConnectionDetail
            registry={registry}
            connection={connection}
            checks={checks}
            rootChecks={rootChecks}
            busy={busy}
            canBindRootHere={canBindRootHere}
            opening={opening}
            onBack={() => go({ kind: "list" })}
            onRename={() => go({ kind: "rename", connectionId: connection.connectionId })}
            onEditAccess={() => go({ kind: "access", connectionId: connection.connectionId })}
            onDelete={() => go({ kind: "delete", connectionId: connection.connectionId })}
            onMount={() => go({ kind: "mount", connectionId: connection.connectionId })}
            onEditMount={(mountId) => go({
              kind: "mount",
              connectionId: connection.connectionId,
              mountId,
            })}
            onForgetMount={(mountId) => go({
              kind: "forget",
              connectionId: connection.connectionId,
              mountId,
            })}
            onCheck={() => void checkConnection(connection)}
            onRevoke={() => void revokePrevious(connection)}
            onCheckRoot={(mountedRoot) => void checkMountedRoot(mountedRoot, connection)}
            onOpenRoot={(mountId) => void openMountedRoot(mountId)}
          />
        )}
        {registry && connection && route.kind === "rename" && (
          <RenameConnectionForm
            connection={connection}
            busy={busy !== null}
            onCancel={() => go({ kind: "detail", connectionId: connection.connectionId })}
            onSubmit={(displayName) => void applyMutation({
              kind: "updateConnectionPresentation",
              expectedDocumentRevision: registry.documentRevision,
              connectionId: connection.connectionId,
              displayName,
              presentationOrder: connection.presentationOrder,
            }, () => ({ kind: "detail", connectionId: connection.connectionId }))}
          />
        )}
        {registry && connection && route.kind === "access" && (
          <ConnectionAccessForm
            mode="edit"
            connection={connection}
            busy={busy !== null}
            onCancel={() => go({ kind: "detail", connectionId: connection.connectionId })}
            onSubmit={(draft) => void applyMutation({
              kind: "replaceConnectionAccess",
              expectedDocumentRevision: registry.documentRevision,
              connectionId: connection.connectionId,
              expectedConnectionRevision: connection.connectionRevision,
              endpoint: draft.endpoint,
              addressing: draft.addressing,
              transport: draft.transport,
              credential: draft.replaceCredential
                ? { kind: "replace", source: draft.credentialSource }
                : { kind: "keepCurrent" },
            }, () => ({ kind: "detail", connectionId: connection.connectionId }))}
          />
        )}
        {registry && connection && route.kind === "mount" && (
          <MountRootForm
            connection={connection}
            mountedRoot={route.mountId
              ? registry.mountedRoots.find((item) => item.mountId === route.mountId)
              : undefined}
            discovery={discovery}
            busy={busy !== null}
            onCancel={() => go({ kind: "detail", connectionId: connection.connectionId })}
            onDiscover={(cursor) => void discoverBuckets(connection, cursor)}
            onSubmit={(draft, mountId) => void applyMutation(mountId ? {
              kind: "updateMountedRoot",
              expectedDocumentRevision: registry.documentRevision,
              mountId,
              displayName: draft.displayName,
              bucket: draft.bucket,
              prefix: draft.prefix,
              regionBinding: draft.regionBinding,
            } : {
              kind: "createMountedRoot",
              expectedDocumentRevision: registry.documentRevision,
              connectionId: connection.connectionId,
              displayName: draft.displayName,
              bucket: draft.bucket,
              prefix: draft.prefix,
              regionBinding: draft.regionBinding,
            }, () => ({ kind: "detail", connectionId: connection.connectionId }))}
          />
        )}
        {registry && connection && route.kind === "delete" && (
          <InlineConfirmation
            title={t("connections.deleteConfirmTitle")}
            message={t("connections.deleteConfirmMessage")}
            confirmLabel={t("connections.delete")}
            busy={busy !== null}
            onCancel={() => go({ kind: "detail", connectionId: connection.connectionId })}
            onConfirm={() => void applyMutation({
              kind: "deleteConnection",
              expectedDocumentRevision: registry.documentRevision,
              connectionId: connection.connectionId,
              expectedConnectionRevision: connection.connectionRevision,
            }, () => ({ kind: "list" }))}
          />
        )}
        {registry && route.kind === "forget" && (
          <InlineConfirmation
            title={t("connections.forgetConfirmTitle")}
            message={t("connections.forgetConfirmMessage")}
            confirmLabel={t("connections.forget")}
            busy={busy !== null}
            onCancel={() => go({ kind: "detail", connectionId: route.connectionId })}
            onConfirm={() => void applyMutation({
              kind: "forgetMountedRoot",
              expectedDocumentRevision: registry.documentRevision,
              mountId: route.mountId,
            }, () => ({ kind: "detail", connectionId: route.connectionId }))}
          />
        )}
      </div>

      {registry && (
        <footer className="connections-sidebar__footer">
          <span>{t("connections.capacity", { count: registry.connections.length })}</span>
          <span>{t("connections.mountCount", { count: registry.mountedRoots.length })}</span>
        </footer>
      )}
    </div>
  );
}

export function RegistryUnavailable({
  runtime,
  busy,
  onRecover,
  onRetry,
}: {
  runtime: Exclude<ConnectionRegistryRuntime, { status: "ready" }>;
  busy: boolean;
  onRecover(): Promise<void>;
  onRetry(): Promise<void>;
}) {
  const { t } = useI18n();
  const detail = runtime.status === "secondProcessLock"
    ? t("connections.secondProcess")
    : runtime.status === "unsupportedVersion"
      ? t("connections.unsupportedVersion", { version: runtime.schemaVersion })
      : runtime.status === "recoveryRequired"
        ? t("connections.recoveryRequired", { revision: runtime.documentRevision })
        : runtime.status === "damaged"
          ? t("connections.damaged")
          : t("connections.unavailable");
  const recovering = runtime.status === "recoveryRequired";
  return (
    <div className="connections-sidebar__state is-error">
      <strong>{t("connections.notReady")}</strong>
      <p>{detail}</p>
      <button
        type="button"
        disabled={busy}
        onClick={() => void (recovering ? onRecover() : onRetry())}
      >
        {busy && recovering ? t("connections.recovering") : recovering
          ? t("connections.recover")
          : t("connections.retry")}
      </button>
    </div>
  );
}

export function RegistrySettings({
  busy,
  onBack,
  onExport,
  onImport,
  onReset,
}: {
  busy: boolean;
  onBack(): void;
  onExport(): void;
  onImport(): void;
  onReset(): void;
}) {
  const { t } = useI18n();
  return (
    <section className="connections-sidebar__route">
      <RouteHeader title={t("connections.portableSettings")} onBack={onBack} />
      <div className="connections-sidebar__notice">
        <strong>{t("connections.portableSafeTitle")}</strong>
        <span>{t("connections.portableSafeMessage")}</span>
      </div>
      <div className="connections-sidebar__actions">
        <button type="button" disabled={busy} onClick={onExport}>
          {t("connections.export")}
        </button>
        <button type="button" disabled={busy} onClick={onImport}>
          {t("connections.import")}
        </button>
      </div>
      <div className="connections-sidebar__notice is-warning">
        <strong>{t("connections.importWarningTitle")}</strong>
        <span>{t("connections.importWarningMessage")}</span>
      </div>
      <div className="connections-sidebar__section-heading">
        <div>
          <strong>{t("connections.resetAll")}</strong>
          <span>{t("connections.resetDescription")}</span>
        </div>
        <button type="button" className="is-danger" disabled={busy} onClick={onReset}>
          {t("connections.resetAll")}
        </button>
      </div>
    </section>
  );
}

function ConnectionList({
  registry,
  checks,
  busy,
  onOpen,
  onCreate,
}: {
  registry: ConnectionRegistrySnapshot;
  checks: Record<string, { revision: string; availability: ConnectionAvailability }>;
  busy: string | null;
  onOpen(connectionId: string): void;
  onCreate(): void;
}) {
  const { t } = useI18n();
  if (registry.connections.length === 0) {
    return (
      <div className="connections-sidebar__state">
        <WorkbenchIcon name="connections" />
        <strong>{t("connections.emptyTitle")}</strong>
        <p>{t("connections.emptyMessage")}</p>
        <button type="button" disabled={busy !== null} onClick={onCreate}>
          {t("connections.new")}
        </button>
      </div>
    );
  }
  return (
    <div className="connections-sidebar__list">
      {registry.connections.map((connection) => {
        const check = checks[connection.connectionId];
        const availability = check?.revision === connection.connectionRevision
          ? check.availability
          : connection.availability;
        const mountCount = registry.mountedRoots.filter(
          (root) => root.connectionId === connection.connectionId,
        ).length;
        return (
          <button
            key={connection.connectionId}
            type="button"
            className="connections-sidebar__connection-row"
            data-connection-id={connection.connectionId}
            onClick={() => onOpen(connection.connectionId)}
          >
            <span className="connections-sidebar__connection-icon">
              <WorkbenchIcon name="connections" />
            </span>
            <span className="connections-sidebar__connection-copy">
              <strong>{connection.displayName}</strong>
              <small>{endpointLabel(connection.endpoint)}</small>
              <span>
                {availability} · {t("connections.mountCount", { count: mountCount })}
              </span>
            </span>
            {connection.transport === "httpCleartext" && (
              <span className="connections-sidebar__http">HTTP</span>
            )}
            <WorkbenchIcon name="chevron" />
          </button>
        );
      })}
    </div>
  );
}

function ConnectionDetail({
  registry,
  connection,
  checks,
  rootChecks,
  busy,
  canBindRootHere,
  opening,
  onBack,
  onRename,
  onEditAccess,
  onDelete,
  onMount,
  onEditMount,
  onForgetMount,
  onCheck,
  onRevoke,
  onCheckRoot,
  onOpenRoot,
}: {
  registry: ConnectionRegistrySnapshot;
  connection: ConnectionProjection;
  checks: Record<string, { revision: string; availability: ConnectionAvailability }>;
  rootChecks: Record<string, string>;
  busy: string | null;
  canBindRootHere: boolean;
  opening: boolean;
  onBack(): void;
  onRename(): void;
  onEditAccess(): void;
  onDelete(): void;
  onMount(): void;
  onEditMount(mountId: string): void;
  onForgetMount(mountId: string): void;
  onCheck(): void;
  onRevoke(): void;
  onCheckRoot(root: MountedRootProjection): void;
  onOpenRoot(mountId: string): void;
}) {
  const { t } = useI18n();
  const mountedRoots = registry.mountedRoots.filter(
    (root) => root.connectionId === connection.connectionId,
  );
  const check = checks[connection.connectionId];
  const availability = check?.revision === connection.connectionRevision
    ? check.availability
    : connection.availability;
  return (
    <div className="connections-sidebar__route">
      <RouteHeader title={connection.displayName} onBack={onBack} />
      {connection.transport === "httpCleartext" && (
        <div className="connections-sidebar__notice is-warning">
          <strong>{t("connections.cleartextTitle")}</strong>
          <span>{t("connections.cleartextMessage")}</span>
        </div>
      )}
      <dl className="connections-sidebar__definition">
        <div><dt>{t("connections.endpoint")}</dt><dd>{endpointLabel(connection.endpoint)}</dd></div>
        <div><dt>{t("connections.revision")}</dt><dd>{connection.connectionRevision}</dd></div>
        <div><dt>{t("connections.credential")}</dt><dd>{credentialLabel(connection.credentialSource)}</dd></div>
        <div><dt>{t("connections.availability")}</dt><dd>{availability}</dd></div>
      </dl>
      <div className="connections-sidebar__actions">
        <button type="button" disabled={busy !== null} onClick={onCheck}>
          {busy === `check:${connection.connectionId}` ? t("connections.checking") : t("connections.check")}
        </button>
        <button type="button" disabled={busy !== null} onClick={onRename}>{t("connections.rename")}</button>
        <button type="button" disabled={busy !== null} onClick={onEditAccess}>{t("connections.editAccess")}</button>
        <button type="button" disabled={busy !== null} onClick={onRevoke}>{t("connections.revokePrevious")}</button>
        <button type="button" className="is-danger" disabled={busy !== null} onClick={onDelete}>{t("connections.delete")}</button>
      </div>

      <div className="connections-sidebar__section-heading">
        <div>
          <strong>{t("connections.mountedRoots")}</strong>
          <span>{t("connections.mountedRootsHelp")}</span>
        </div>
        <button type="button" disabled={busy !== null} onClick={onMount}>{t("connections.addMount")}</button>
      </div>
      {mountedRoots.length === 0 ? (
        <p className="connections-sidebar__empty-copy">{t("connections.noMounts")}</p>
      ) : mountedRoots.map((root) => (
        <article key={root.mountId} className="connections-sidebar__mount" data-mount-id={root.mountId}>
          <header>
            <div>
              <strong>{root.displayName}</strong>
              <code>{`s3://${root.bucket}${root.prefix ? `/${root.prefix}` : ""}`}</code>
            </div>
            {connection.transport === "httpCleartext" && <span>HTTP</span>}
          </header>
          {rootChecks[root.mountId] && <p>{rootChecks[root.mountId]}</p>}
          <div className="connections-sidebar__actions">
            <button
              type="button"
              disabled={busy !== null || opening}
              onClick={() => onOpenRoot(root.mountId)}
            >
              {canBindRootHere ? t("connections.openHere") : t("connections.openNewWindow")}
            </button>
            <button type="button" disabled={busy !== null} onClick={() => onCheckRoot(root)}>
              {busy === `root-check:${root.mountId}` ? t("connections.checking") : t("connections.checkRoot")}
            </button>
            <button type="button" disabled={busy !== null} onClick={() => onEditMount(root.mountId)}>{t("connections.edit")}</button>
            <button type="button" disabled={busy !== null} onClick={() => onForgetMount(root.mountId)}>{t("connections.forget")}</button>
          </div>
        </article>
      ))}
    </div>
  );
}

interface ConnectionDraft {
  displayName: string;
  endpoint: ConnectionEndpoint;
  addressing: ConnectionAddressing;
  transport: ConnectionTransport;
  credentialSource: CredentialSource;
  replaceCredential: boolean;
}

export function ConnectionAccessForm({
  mode,
  connection,
  busy,
  onCancel,
  onSubmit,
}: {
  mode: "create" | "edit";
  connection?: ConnectionProjection;
  busy: boolean;
  onCancel(): void;
  onSubmit(draft: ConnectionDraft): void;
}) {
  const { t } = useI18n();
  const originalEndpoint = connection?.endpoint ?? {
    kind: "awsRegional" as const,
    region: "us-east-1",
  };
  const [displayName, setDisplayName] = useState(connection?.displayName ?? "");
  const [endpointKind, setEndpointKind] = useState<ConnectionEndpoint["kind"]>(
    originalEndpoint.kind,
  );
  const [region, setRegion] = useState(
    originalEndpoint.kind === "awsRegional" ? originalEndpoint.region : "us-east-1",
  );
  const [baseUrl, setBaseUrl] = useState(
    originalEndpoint.kind === "custom" ? originalEndpoint.baseUrl : "https://",
  );
  const [signingRegion, setSigningRegion] = useState(
    originalEndpoint.kind === "custom" ? originalEndpoint.signingRegion : "us-east-1",
  );
  const [defaultBucketRegion, setDefaultBucketRegion] = useState(
    originalEndpoint.kind === "custom"
      ? originalEndpoint.defaultBucketRegion
      : "us-east-1",
  );
  const [addressing, setAddressing] = useState<ConnectionAddressing>(
    connection?.addressing ?? "pathStyle",
  );
  const [transport, setTransport] = useState<ConnectionTransport>(
    connection?.transport ?? "httpsSystemTrust",
  );
  const [replaceCredential, setReplaceCredential] = useState(mode === "create");
  const originalSource = connection?.credentialSource ?? { kind: "environmentOnly" as const };
  const [sourceKind, setSourceKind] = useState<CredentialSource["kind"]>(originalSource.kind);
  const [profileName, setProfileName] = useState(
    originalSource.kind === "sharedStaticProfile" ? originalSource.profileName : "default",
  );

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const endpoint: ConnectionEndpoint = endpointKind === "awsRegional"
      ? { kind: "awsRegional", region }
      : { kind: "custom", baseUrl, signingRegion, defaultBucketRegion };
    const credentialSource: CredentialSource = sourceKind === "sharedStaticProfile"
      ? { kind: "sharedStaticProfile", profileName }
      : { kind: sourceKind };
    onSubmit({
      displayName,
      endpoint,
      addressing,
      transport,
      credentialSource,
      replaceCredential,
    });
  };

  return (
    <form className="connections-sidebar__form" onSubmit={submit}>
      <RouteHeader
        title={mode === "create" ? t("connections.new") : t("connections.editAccess")}
        onBack={onCancel}
      />
      {mode === "create" && (
        <Field label={t("connections.name")}>
          <input required maxLength={256} value={displayName} onChange={(event) => setDisplayName(event.target.value)} />
        </Field>
      )}
      <Field label={t("connections.endpointType")}>
        <select value={endpointKind} onChange={(event) => setEndpointKind(event.target.value as ConnectionEndpoint["kind"])}>
          <option value="awsRegional">{t("connections.awsRegional")}</option>
          <option value="custom">{t("connections.customEndpoint")}</option>
        </select>
      </Field>
      {endpointKind === "awsRegional" ? (
        <Field label={t("connections.region")}>
          <input required value={region} onChange={(event) => setRegion(event.target.value)} />
        </Field>
      ) : (
        <>
          <Field label={t("connections.baseUrl")}>
            <input required inputMode="url" value={baseUrl} onChange={(event) => setBaseUrl(event.target.value)} />
          </Field>
          <Field label={t("connections.signingRegion")}>
            <input required value={signingRegion} onChange={(event) => setSigningRegion(event.target.value)} />
          </Field>
          <Field label={t("connections.defaultBucketRegion")}>
            <input required value={defaultBucketRegion} onChange={(event) => setDefaultBucketRegion(event.target.value)} />
          </Field>
        </>
      )}
      <Field label={t("connections.addressing")}>
        <select value={addressing} onChange={(event) => setAddressing(event.target.value as ConnectionAddressing)}>
          <option value="pathStyle">{t("connections.pathStyle")}</option>
          <option value="virtualHostedStyle">{t("connections.virtualHostedStyle")}</option>
        </select>
      </Field>
      <Field label={t("connections.transport")}>
        <select value={transport} onChange={(event) => setTransport(event.target.value as ConnectionTransport)}>
          <option value="httpsSystemTrust">{t("connections.httpsSystemTrust")}</option>
          <option value="httpCleartext">{t("connections.httpCleartext")}</option>
        </select>
      </Field>
      {transport === "httpCleartext" && (
        <div className="connections-sidebar__notice is-warning">
          <strong>{t("connections.cleartextTitle")}</strong>
          <span>{t("connections.cleartextMessage")}</span>
        </div>
      )}
      {mode === "edit" && (
        <label className="connections-sidebar__checkbox">
          <input type="checkbox" checked={replaceCredential} onChange={(event) => setReplaceCredential(event.target.checked)} />
          <span>{t("connections.replaceCredential")}</span>
        </label>
      )}
      {(mode === "create" || replaceCredential) && (
        <>
          <Field label={t("connections.credentialSource")}>
            <select value={sourceKind} onChange={(event) => setSourceKind(event.target.value as CredentialSource["kind"])}>
              <option value="environmentOnly">{t("connections.environmentOnly")}</option>
              <option value="sharedStaticProfile">{t("connections.sharedStaticProfile")}</option>
              <option value="keychainStatic">{t("connections.keychainStatic")}</option>
              <option value="anonymous">{t("connections.anonymous")}</option>
            </select>
          </Field>
          {sourceKind === "sharedStaticProfile" && (
            <Field label={t("connections.profileName")}>
              <input required maxLength={128} value={profileName} onChange={(event) => setProfileName(event.target.value)} />
            </Field>
          )}
          <CredentialSourceGuidance sourceKind={sourceKind} />
        </>
      )}
      <FormActions busy={busy} onCancel={onCancel} submitLabel={t("connections.save")} />
    </form>
  );
}

export function CredentialSourceGuidance({
  sourceKind,
}: {
  sourceKind: CredentialSource["kind"];
}) {
  const { t } = useI18n();
  const content = sourceKind === "environmentOnly"
    ? {
        title: t("connections.environmentGuidanceTitle"),
        message: t("connections.environmentGuidanceMessage"),
      }
    : sourceKind === "sharedStaticProfile"
      ? {
          title: t("connections.profileGuidanceTitle"),
          message: t("connections.profileGuidanceMessage"),
        }
      : sourceKind === "keychainStatic"
        ? {
            title: t("connections.nativeHandoffTitle"),
            message: t("connections.keychainGuidanceMessage"),
          }
        : {
            title: t("connections.anonymousGuidanceTitle"),
            message: t("connections.anonymousGuidanceMessage"),
          };
  return (
    <div className="connections-sidebar__notice" data-credential-source={sourceKind}>
      <strong>{content.title}</strong>
      <span>{content.message}</span>
    </div>
  );
}

function RenameConnectionForm({
  connection,
  busy,
  onCancel,
  onSubmit,
}: {
  connection: ConnectionProjection;
  busy: boolean;
  onCancel(): void;
  onSubmit(displayName: string): void;
}) {
  const { t } = useI18n();
  const [displayName, setDisplayName] = useState(connection.displayName);
  return (
    <form className="connections-sidebar__form" onSubmit={(event) => {
      event.preventDefault();
      onSubmit(displayName);
    }}>
      <RouteHeader title={t("connections.rename")} onBack={onCancel} />
      <Field label={t("connections.name")}>
        <input required maxLength={256} value={displayName} onChange={(event) => setDisplayName(event.target.value)} />
      </Field>
      <FormActions busy={busy} onCancel={onCancel} submitLabel={t("connections.save")} />
    </form>
  );
}

export interface MountDraft {
  displayName: string;
  bucket: string;
  prefix: string;
  regionBinding: MountedRootRegionBinding;
}

type BucketRegionResolutionState =
  | { kind: "idle" }
  | { kind: "loading"; taskId: string; bucket: string }
  | { kind: "resolved"; region: string }
  | { kind: "failed"; message: string };

export function MountRootForm({
  connection,
  mountedRoot,
  discovery,
  busy,
  onCancel,
  onDiscover,
  onSubmit,
}: {
  connection: ConnectionProjection;
  mountedRoot?: MountedRootProjection;
  discovery: DiscoveryState;
  busy: boolean;
  onCancel(): void;
  onDiscover(cursor?: string): void;
  onSubmit(draft: MountDraft, mountId?: string): void;
}) {
  const { t } = useI18n();
  const [displayName, setDisplayName] = useState(mountedRoot?.displayName ?? "");
  const [bucket, setBucket] = useState(mountedRoot?.bucket ?? "");
  const [prefix, setPrefix] = useState(mountedRoot?.prefix ?? "");
  const [regionMode, setRegionMode] = useState<MountedRootRegionBinding["kind"]>(
    mountedRoot?.regionBinding.kind ?? "connectionDefault",
  );
  const [region, setRegion] = useState(
    mountedRoot?.regionBinding.kind === "fixed"
      ? mountedRoot.regionBinding.region
      : endpointDefaultRegion(connection.endpoint),
  );
  const [regionResolution, setRegionResolution] =
    useState<BucketRegionResolutionState>({ kind: "idle" });
  const regionResolutionSequence = useRef(0);
  const activeRegionResolution = useRef<string | null>(null);
  useEffect(() => {
    activeRegionResolution.current = null;
    setRegionResolution({ kind: "idle" });
    return () => {
      activeRegionResolution.current = null;
    };
  }, [connection.connectionRevision]);
  const selectBucket = (candidate: BucketCandidate) => {
    activeRegionResolution.current = null;
    setRegionResolution({ kind: "idle" });
    setBucket(candidate.name);
    if (!displayName) setDisplayName(candidate.name);
    if (candidate.region) {
      setRegionMode("fixed");
      setRegion(candidate.region);
    }
  };
  const updateBucket = (nextBucket: string) => {
    activeRegionResolution.current = null;
    setRegionResolution({ kind: "idle" });
    setBucket(nextBucket);
  };
  const resolveAwsRegion = async () => {
    const requestedBucket = bucket.trim();
    if (!requestedBucket) {
      setRegionResolution({
        kind: "failed",
        message: t("connections.resolveAwsRegionNeedsBucket"),
      });
      return;
    }
    regionResolutionSequence.current += 1;
    const token = `${Date.now().toString(36)}.${regionResolutionSequence.current.toString(36)}`;
    const taskId = `bucket-region-task.${token}`;
    const requestId = `bucket-region-request.${token}`;
    activeRegionResolution.current = taskId;
    setRegionResolution({ kind: "loading", taskId, bucket: requestedBucket });
    try {
      const response = await inspectorApi.resolveAwsBucketRegion({
        connectionId: connection.connectionId,
        connectionRevision: connection.connectionRevision,
        bucket: requestedBucket,
        requestId,
        taskId,
      });
      if (
        activeRegionResolution.current !== response.taskId
        || bucket.trim() !== requestedBucket
      ) return;
      setRegionMode("fixed");
      setRegion(response.region);
      setRegionResolution({ kind: "resolved", region: response.region });
    } catch (error) {
      if (activeRegionResolution.current !== taskId) return;
      setRegionResolution({ kind: "failed", message: errorMessage(error) });
    }
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (regionResolution.kind === "loading") return;
    onSubmit({
      displayName,
      bucket,
      prefix: prefix.endsWith("/") ? prefix.slice(0, -1) : prefix,
      regionBinding: regionMode === "fixed"
        ? { kind: "fixed", region }
        : { kind: "connectionDefault" },
    }, mountedRoot?.mountId);
  };
  return (
    <form className="connections-sidebar__form" onSubmit={submit}>
      <RouteHeader
        title={mountedRoot ? t("connections.editMount") : t("connections.addMount")}
        onBack={onCancel}
      />
      {!mountedRoot && (
        <section className="connections-sidebar__discovery">
          <div>
            <strong>{t("connections.bucketDiscovery")}</strong>
            <span>{t("connections.bucketDiscoveryOptional")}</span>
          </div>
          <button
            type="button"
            disabled={busy || discovery.kind === "loading"}
            onClick={() => onDiscover()}
          >
            {discovery.kind === "loading" ? t("connections.discovering") : t("connections.discover")}
          </button>
          {discovery.kind === "failed" && (
            <div className="connections-sidebar__notice is-error">
              <span>{discovery.message}</span>
              <small>{t("connections.manualFallback")}</small>
            </div>
          )}
          {(discovery.kind === "available" || discovery.kind === "loading")
            && discovery.buckets.length > 0 && (
              <div className="connections-sidebar__bucket-list">
                {discovery.buckets.map((candidate) => (
                  <button key={candidate.name} type="button" onClick={() => selectBucket(candidate)}>
                    <strong>{candidate.name}</strong>
                    <span>{candidate.region ?? t("connections.connectionDefault")}</span>
                  </button>
                ))}
                {discovery.kind === "available" && discovery.nextCursor && (
                  <button type="button" onClick={() => onDiscover(discovery.nextCursor)}>
                    {t("connections.loadMore")}
                  </button>
                )}
              </div>
            )}
        </section>
      )}
      <div className="connections-sidebar__section-heading is-compact">
        <div>
          <strong>{t("connections.manualMount")}</strong>
          <span>{t("connections.manualFallback")}</span>
        </div>
      </div>
      <Field label={t("connections.mountName")}>
        <input required maxLength={256} value={displayName} onChange={(event) => setDisplayName(event.target.value)} />
      </Field>
      <Field label={t("connections.bucket")}>
        <input required value={bucket} onChange={(event) => updateBucket(event.target.value)} />
      </Field>
      {connection.endpoint.kind === "awsRegional" && (
        <section className="connections-sidebar__notice">
          <strong>{t("connections.resolveAwsRegion")}</strong>
          <span>{t("connections.resolveAwsRegionHelp")}</span>
          <div className="connections-sidebar__actions">
            <button
              type="button"
              disabled={busy || regionResolution.kind === "loading"}
              onClick={() => void resolveAwsRegion()}
            >
              {regionResolution.kind === "loading"
                ? t("connections.resolvingAwsRegion")
                : t("connections.resolveAwsRegion")}
            </button>
          </div>
          {regionResolution.kind === "resolved" && (
            <small>{t("connections.resolvedAwsRegion", {
              region: regionResolution.region,
            })}</small>
          )}
          {regionResolution.kind === "failed" && (
            <small>{regionResolution.message} {t("connections.manualFallback")}</small>
          )}
        </section>
      )}
      <Field label={t("connections.prefix")}>
        <input value={prefix} onChange={(event) => setPrefix(event.target.value)} placeholder="tables/orders" />
      </Field>
      <Field label={t("connections.regionBinding")}>
        <select value={regionMode} onChange={(event) => {
          activeRegionResolution.current = null;
          setRegionResolution({ kind: "idle" });
          setRegionMode(event.target.value as MountedRootRegionBinding["kind"]);
        }}>
          <option value="connectionDefault">{t("connections.connectionDefault")}</option>
          <option value="fixed">{t("connections.fixedRegion")}</option>
        </select>
      </Field>
      {regionMode === "fixed" && (
        <Field label={t("connections.region")}>
          <input required value={region} onChange={(event) => {
            activeRegionResolution.current = null;
            setRegionResolution({ kind: "idle" });
            setRegion(event.target.value);
          }} />
        </Field>
      )}
      <FormActions
        busy={busy}
        submitDisabled={regionResolution.kind === "loading"}
        onCancel={onCancel}
        submitLabel={t("connections.saveMount")}
      />
    </form>
  );
}

function InlineConfirmation({
  title,
  message,
  confirmLabel,
  busy,
  onCancel,
  onConfirm,
}: {
  title: string;
  message: string;
  confirmLabel: string;
  busy: boolean;
  onCancel(): void;
  onConfirm(): void;
}) {
  const { t } = useI18n();
  return (
    <section className="connections-sidebar__confirmation">
      <RouteHeader title={title} onBack={onCancel} />
      <p>{message}</p>
      <div className="connections-sidebar__form-actions">
        <button type="button" autoFocus disabled={busy} onClick={onCancel}>{t("connections.cancel")}</button>
        <button type="button" className="is-danger" disabled={busy} onClick={onConfirm}>{confirmLabel}</button>
      </div>
    </section>
  );
}

function RouteHeader({ title, onBack }: { title: string; onBack(): void }) {
  const { t } = useI18n();
  return (
    <header className="connections-sidebar__route-header">
      <button type="button" aria-label={t("connections.back")} onClick={onBack}>
        <span aria-hidden="true">←</span>
      </button>
      <h3>{title}</h3>
    </header>
  );
}

function Field({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <label className="connections-sidebar__field">
      <span>{label}</span>
      {children}
    </label>
  );
}

function FormActions({
  busy,
  submitDisabled = false,
  onCancel,
  submitLabel,
}: {
  busy: boolean;
  submitDisabled?: boolean;
  onCancel(): void;
  submitLabel: string;
}) {
  const { t } = useI18n();
  return (
    <div className="connections-sidebar__form-actions">
      <button type="button" disabled={busy} onClick={onCancel}>{t("connections.cancel")}</button>
      <button type="submit" className="is-primary" disabled={busy || submitDisabled}>
        {busy ? t("connections.saving") : submitLabel}
      </button>
    </div>
  );
}

function endpointLabel(endpoint: ConnectionEndpoint): string {
  return endpoint.kind === "awsRegional"
    ? `AWS · ${endpoint.region}`
    : endpoint.baseUrl;
}

function endpointDefaultRegion(endpoint: ConnectionEndpoint): string {
  return endpoint.kind === "awsRegional"
    ? endpoint.region
    : endpoint.defaultBucketRegion;
}

function credentialLabel(source: CredentialSource): string {
  switch (source.kind) {
    case "keychainStatic": return "macOS Keychain";
    case "environmentOnly": return "Environment fields";
    case "sharedStaticProfile": return `Shared profile · ${source.profileName}`;
    case "anonymous": return "Anonymous";
  }
}
