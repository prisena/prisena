import {
  useEffect,
  useRef,
  useState,
  type FormEvent,
} from "react";
import {
  type BucketCandidate,
  type ConnectionAddressing,
  type ConnectionEndpoint,
  inspectorApi,
  type ConnectionProjection,
  type ConnectionRegistryRuntime,
  type ConnectionRegistrySnapshot,
  type ConnectionTransport,
  type CredentialSource,
  type CredentialVaultProjection,
  type MountedRootProjection,
  type MountedRootRegionBinding,
} from "../../api";
import { useI18n } from "../../i18n";
import { RouteHeader, Field, FormActions } from "./ConnectionFormParts";
import { HdfsConnectionForm, HdfsMountForm } from "./HdfsConnectionForm";
import { currentHdfsCheck, HdfsCheckResult, useHdfsCheckRetryPending } from "./HdfsCheckResult";
import { HdfsRootCheckResult } from "./HdfsRootCheckResult";
import { hdfsConnectionCheckNoticeKey } from "./connectionCheckNotice";
import { SftpConnectionForm, SftpMountForm } from "./SftpConnectionForm";
import { SftpRootCheckResult } from "./SftpRootCheckResult";
import { SftpTrustPanel } from "./SftpTrustPanel";
import { FtpsConnectionForm, FtpsMountForm } from "./FtpsConnectionForm";
import { FtpsRootCheckResult } from "./FtpsRootCheckResult";
import { FtpsTrustPanel } from "./FtpsTrustPanel";
import { useSftpConnectionsAvailable } from "./sftpAvailability";
import { sftpLocationLabel, sftpTrustBlocksConnections, sftpTrustState, SFTP_TRUST_MESSAGES } from "./sftpTrust";
import {
  ftpsLocationLabel,
  ftpsModeKey,
  ftpsTrustBlocksConnections,
  ftpsTrustState,
  FTPS_TRUST_MESSAGES,
} from "./ftpsTrust";
import type {
  FtpsConnectionFormDraft,
  FtpsMountFormDraft,
  HdfsConnectionFormDraft,
  HdfsMountFormDraft,
  SftpConnectionFormDraft,
  SftpMountFormDraft,
} from "../../types";
import { errorMessage } from "../../shared/errors";
import {
  currentFtpsRootCheck,
  currentHdfsRootCheck,
  currentSftpRootCheck,
  type DiscoveryState,
  type ConnectionCheckRecord,
  type FtpsRootCheckRecord,
  type HdfsRootCheckRecord,
  type SftpRootCheckRecord,
} from "./connectionsState";
import { useConnectionsRegistry } from "./useConnectionsRegistry";
import { CredentialVaultControls, credentialProtectionLabel } from "./CredentialVaultControls";
import { useCredentialVault } from "./useCredentialVault";
import { Spinner } from "../primitives/Spinner";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { DropdownMenu, DropdownMenuItem, DropdownMenuSeparator } from "../overlays/DropdownMenu";


interface ConnectionsSidebarProps {
  canBindRootHere: boolean;
  rootSelectionInFlight: boolean;
  onOpenMountedRoot(
    mountId: string,
    disposition: "focusOrOpen" | "newWindow",
  ): Promise<void>;
}


/**
 * Application-wide access management projected into one Window's Primary
 * Sidebar. Secrets never enter this module: vault-static selection only
 * asks the native authority to begin its owner-Window secure handoff.
 */
export function ConnectionsSidebar({
  canBindRootHere,
  rootSelectionInFlight,
  onOpenMountedRoot,
}: ConnectionsSidebarProps) {
  const { t } = useI18n();
  const failureRef = useRef<HTMLDivElement>(null);
  const { state, registry, connection, actions } = useConnectionsRegistry({
    canBindRootHere,
    onOpenMountedRoot,
  });
  const { route, busy, notice, failure, checks, rootChecks, sftpRootChecks, ftpsRootChecks, hdfsRootChecks, discovery } = state;
  const {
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
  } = actions;
  const runtime = state.runtime;
  const vault = useCredentialVault();
  const sftpAvailable = useSftpConnectionsAvailable();
  // FTPS runs on the same opt-in Storage Browser (WP11b): one frozen flag.
  const ftpsAvailable = sftpAvailable;
  // A failure is announced by moving focus to it, which is a view concern:
  // the state layer records that something failed, not where the eye goes.
  useEffect(() => {
    if (failure) failureRef.current?.focus();
  }, [failure]);

  return (
    <div className="connections-sidebar">
      <header className="connections-sidebar__header">
        <div>
          <h2>{t("connections.title")}</h2>
        </div>
        <div className="connections-sidebar__header-actions">
          {registry && registry.connections.length > 0 && route.kind === "list" && (
            <button
              type="button"
              aria-label={t("connections.new")}
              title={t("connections.new")}
              disabled={busy !== null || registry.connections.length >= 256}
              onClick={() => go({ kind: "create" })}
            >
              <WorkbenchIcon name="add" />
            </button>
          )}
          <ConnectionsActionMenu label={t("connections.pageActions")} disabled={busy !== null}>
            <DropdownMenuItem className="connections-action-menu__item" onSelect={() => void refresh()}>
              {t("connections.refresh")}
            </DropdownMenuItem>
            {registry && <>
              <DropdownMenuSeparator className="connections-action-menu__separator" />
              <DropdownMenuItem className="connections-action-menu__item" onSelect={() => go({ kind: "settings" })}>
                {t("connections.portableSettings")}
              </DropdownMenuItem>
            </>}
          </ConnectionsActionMenu>
        </div>
      </header>

      <div className="connections-sidebar__body">
        <CredentialVaultControls
          vault={vault.vault}
          busy={busy !== null || vault.busy}
          failure={vault.failure}
          notice={vault.notice}
          onManage={vault.manage}
          onRefresh={vault.refresh}
        />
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
            hdfsAvailable={sftpAvailable}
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
            documentRevision={registry.documentRevision}
            presentationOrder={registry.connections.length}
            busy={busy !== null}
            onCancel={() => go({ kind: "list" })}
            sftpAvailable={sftpAvailable}
            ftpsAvailable={ftpsAvailable}
            onSubmit={(draft) => void applyMutation(draft.protocol === "hdfs" || draft.protocol === "sftp" || draft.protocol === "ftps" ? draft.mutation : {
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
            hdfsAvailable={sftpAvailable}
            vault={vault.vault}
            rootChecks={rootChecks}
            sftpRootChecks={sftpRootChecks}
            ftpsRootChecks={ftpsRootChecks}
            hdfsRootChecks={hdfsRootChecks}
            sftpAvailable={sftpAvailable}
            ftpsAvailable={ftpsAvailable}
            busy={busy}
            canBindRootHere={canBindRootHere}
            rootSelectionInFlight={rootSelectionInFlight}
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
            onCheckRoot={(mountedRoot) => void (connection.access.protocol === "sftp"
              ? checkSftpMountedRoot(mountedRoot, connection)
              : connection.access.protocol === "ftps"
                ? checkFtpsMountedRoot(mountedRoot, connection)
                : connection.access.protocol === "hdfs"
                  ? checkHdfsMountedRoot(mountedRoot, connection)
                  : checkMountedRoot(mountedRoot, connection))}
            onOpenRoot={(mountId) => void openMountedRoot(mountId)}
            onConfirmHostKey={() => void confirmSftpHostKey(connection)}
            onDismissHostKey={() => void clearSftpHostKeyObservation(connection)}
            onConfirmCertificate={() => void confirmFtpsCertificate(connection)}
            onDismissCertificate={() => void clearFtpsCertificateObservation(connection)}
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
            documentRevision={registry.documentRevision}
            connection={connection}
            busy={busy !== null}
            onCancel={() => go({ kind: "detail", connectionId: connection.connectionId })}
            sftpAvailable={sftpAvailable}
            ftpsAvailable={ftpsAvailable}
            onSubmit={(draft) => void applyMutation(draft.protocol === "hdfs" || draft.protocol === "sftp" || draft.protocol === "ftps" ? draft.mutation : {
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
            documentRevision={registry.documentRevision}
            connection={connection}
            mountedRoot={route.mountId
              ? registry.mountedRoots.find((item) => item.mountId === route.mountId)
              : undefined}
            discovery={discovery}
            busy={busy !== null}
            onCancel={() => go({ kind: "detail", connectionId: connection.connectionId })}
            onDiscover={(cursor) => void discoverBuckets(connection, cursor)}
            sftpAvailable={sftpAvailable}
            ftpsAvailable={ftpsAvailable}
            onSubmit={(draft, mountId) => void applyMutation(draft.protocol === "hdfs" || draft.protocol === "sftp" || draft.protocol === "ftps" ? draft.mutation : mountId ? {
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
  hdfsAvailable,
  busy,
  onOpen,
  onCreate,
}: {
  registry: ConnectionRegistrySnapshot;
  checks: Record<string, ConnectionCheckRecord>;
  hdfsAvailable: boolean;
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
        const hdfsCheck = hdfsAvailable ? currentHdfsCheck(check, connection) : undefined;
        const trust = sftpTrustState(connection);
        const certificate = ftpsTrustState(connection);
        const availability = connection.access.protocol === "hdfs"
          ? hdfsCheck ? t(hdfsConnectionCheckNoticeKey(hdfsCheck.outcome)) : "unchecked"
          : sftpTrustBlocksConnections(trust) && trust
          ? t(SFTP_TRUST_MESSAGES[trust.kind])
          : ftpsTrustBlocksConnections(certificate) && certificate
            ? t(FTPS_TRUST_MESSAGES[certificate.kind])
            : check?.revision === connection.connectionRevision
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
              <small>{connectionEndpointLabel(connection)}</small>
              <span>
                {availability} · {t("connections.mountCount", { count: mountCount })}
              </span>
            </span>
            {connection.access.protocol === "s3" && connection.access.config.transport === "httpCleartext" && (
              <span className="connections-sidebar__http">HTTP</span>
            )}
            <WorkbenchIcon name="chevron" />
          </button>
        );
      })}
    </div>
  );
}

export function ConnectionDetail({
  registry,
  connection,
  checks,
  hdfsAvailable,
  vault,
  rootChecks,
  sftpRootChecks,
  ftpsRootChecks,
  hdfsRootChecks = {},
  sftpAvailable,
  ftpsAvailable,
  busy,
  canBindRootHere,
  rootSelectionInFlight,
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
  onConfirmHostKey,
  onDismissHostKey,
  onConfirmCertificate,
  onDismissCertificate,
}: {
  registry: ConnectionRegistrySnapshot;
  connection: ConnectionProjection;
  checks: Record<string, ConnectionCheckRecord>;
  hdfsAvailable: boolean;
  vault: CredentialVaultProjection | null;
  rootChecks: Record<string, string>;
  sftpRootChecks: Record<string, SftpRootCheckRecord>;
  ftpsRootChecks: Record<string, FtpsRootCheckRecord>;
  hdfsRootChecks?: Record<string, HdfsRootCheckRecord>;
  sftpAvailable: boolean;
  ftpsAvailable: boolean;
  busy: string | null;
  canBindRootHere: boolean;
  rootSelectionInFlight: boolean;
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
  onConfirmHostKey(): void;
  onDismissHostKey(): void;
  onConfirmCertificate(): void;
  onDismissCertificate(): void;
}) {
  const { t } = useI18n();
  const sftp = connection.access.protocol === "sftp";
  const ftps = connection.access.protocol === "ftps";
  // Only the opt-in Storage Browser has SFTP and FTPS Drivers (WP10b,
  // WP11b). Without it a saved SFTP or FTPS row is read-only: native refuses
  // every change to it.
  const readOnly = (sftp && !sftpAvailable) || (ftps && !ftpsAvailable);
  const remoteOperations = connection.access.protocol === "s3" || (sftp && sftpAvailable) || (ftps && ftpsAvailable)
    || (connection.access.protocol === "hdfs" && hdfsAvailable);
  const mountedRoots = registry.mountedRoots.filter(
    (root) => root.connectionId === connection.connectionId,
  );
  const check = checks[connection.connectionId];
  const hdfsCheck = hdfsAvailable ? currentHdfsCheck(check, connection) : undefined;
  const hdfsRetryPending = useHdfsCheckRetryPending(hdfsCheck);
  const checkAvailable = remoteOperations || (connection.access.protocol === "hdfs" && hdfsAvailable);
  const availability = connection.access.protocol === "hdfs"
    ? hdfsCheck ? t(hdfsConnectionCheckNoticeKey(hdfsCheck.outcome)) : "unchecked"
    : check?.revision === connection.connectionRevision
    ? check.availability
    : connection.availability;
  return (
    <div className="connections-sidebar__route">
      <RouteHeader title={connection.displayName} onBack={onBack} actions={(
        <ConnectionsActionMenu label={t("connections.connectionActions")} disabled={busy !== null}>
          <DropdownMenuItem disabled={readOnly} className="connections-action-menu__item" onSelect={onRename}>{t("connections.rename")}</DropdownMenuItem>
          <DropdownMenuItem disabled={readOnly} className="connections-action-menu__item" onSelect={onRevoke}>{t("connections.revokePrevious")}</DropdownMenuItem>
          <DropdownMenuSeparator className="connections-action-menu__separator" />
          <DropdownMenuItem disabled={readOnly} className="connections-action-menu__item is-danger" onSelect={onDelete}>{t("connections.delete")}</DropdownMenuItem>
        </ConnectionsActionMenu>
      )} />
      {connection.access.protocol === "s3" && connection.access.config.transport === "httpCleartext" && (
        <div className="connections-sidebar__notice is-warning">
          <strong>{t("connections.cleartextTitle")}</strong>
          <span>{t("connections.cleartextMessage")}</span>
        </div>
      )}
      {connection.access.protocol === "hdfs" && (hdfsAvailable
        ? <div className="connections-sidebar__notice" data-connection-protocol="hdfs">
          <strong>{t("connections.hdfs.check.availableTitle")}</strong>
          <span>{t("connections.hdfs.check.availableMessage")}</span>
          <small>{t("connections.hdfs.check.numericOnly")}</small>
        </div> : <HdfsUnavailableNotice />)}
      {sftp && !sftpAvailable && (
        <div className="connections-sidebar__notice" data-connection-protocol="sftp">
          <strong>{t("connections.sftp.optInTitle")}</strong>
          <span>{t("connections.sftp.optInMessage")}</span>
        </div>
      )}
      {ftps && !ftpsAvailable && (
        <div className="connections-sidebar__notice" data-connection-protocol="ftps">
          <strong>{t("connections.ftp.optInTitle")}</strong>
          <span>{t("connections.ftp.optInMessage")}</span>
        </div>
      )}
      <dl className="connections-sidebar__definition">
        <div><dt>{t("connections.endpoint")}</dt><dd>{connectionEndpointLabel(connection)}</dd></div>
        {connection.access.protocol === "sftp" && (
          <div><dt>{t("connections.sftp.authentication")}</dt><dd>{t(connection.access.config.authentication === "password"
            ? "connections.sftp.methodPassword" : "connections.sftp.methodPrivateKey")}</dd></div>
        )}
        {connection.access.protocol === "ftps" && <>
          <div><dt>{t("connections.ftp.mode")}</dt><dd>{t(ftpsModeKey(connection.access.config.mode))}</dd></div>
          <div><dt>{t("connections.ftp.username")}</dt><dd>{connection.access.config.username}</dd></div>
        </>}
        <div><dt>{t("connections.credential")}</dt><dd>{connection.credentialSource.kind === "anonymous"
          ? t("connections.anonymous") : credentialProtectionLabel(vault, t)}</dd></div>
        <div><dt>{t("connections.availability")}</dt><dd>{availability}</dd></div>
      </dl>
      {sftp && <p className="connections-sidebar__empty-copy">{t("connections.sftp.perOperationCredential")}</p>}
      {sftp && (
        <SftpTrustPanel
          connection={connection}
          busy={busy !== null || !sftpAvailable}
          onConfirm={onConfirmHostKey}
          onDismiss={onDismissHostKey}
        />
      )}
      {ftps && <p className="connections-sidebar__empty-copy">{t("connections.ftp.perOperationCredential")}</p>}
      {ftps && (
        <FtpsTrustPanel
          connection={connection}
          busy={busy !== null || !ftpsAvailable}
          onConfirm={onConfirmCertificate}
          onDismiss={onDismissCertificate}
        />
      )}
      <div className="connections-sidebar__actions">
        <button type="button" disabled={busy !== null || !checkAvailable || hdfsRetryPending} onClick={onCheck}>
          {busy === `check:${connection.connectionId}` ? t("connections.checking") : t("connections.check")}
        </button>
        <button type="button" disabled={busy !== null || readOnly} onClick={onEditAccess}>{t("connections.editAccess")}</button>
      </div>

      {hdfsCheck && <HdfsCheckResult response={hdfsCheck} />}

      <details className="connections-sidebar__technical">
        <summary>{t("connections.technicalDetails")}</summary>
        <dl className="connections-sidebar__definition">
          <div><dt>{t("connections.revision")}</dt><dd>{connection.connectionRevision}</dd></div>
        </dl>
      </details>

      <div className="connections-sidebar__section-heading">
        <div>
          <strong>{t("connections.mountedRoots")}</strong>
          <span>{t("connections.mountedRootsHelp")}</span>
        </div>
        <button type="button" disabled={busy !== null || readOnly || mountedRoots.length >= 32 || registry.mountedRoots.length >= 1024} onClick={onMount}>{t("connections.addMount")}</button>
      </div>
      {mountedRoots.length === 0 ? (
        <p className="connections-sidebar__empty-copy">{t("connections.noMounts")}</p>
      ) : mountedRoots.map((root) => (
        <article key={root.mountId} className="connections-sidebar__mount" data-mount-id={root.mountId}>
          <header>
            <div>
              <strong>{root.displayName}</strong>
              <code>{mountedRootLabel(root)}</code>
            </div>
            {connection.access.protocol === "s3" && connection.access.config.transport === "httpCleartext" && <span>HTTP</span>}
          </header>
          {connection.access.protocol === "s3" && root.root.protocol === "s3" && rootChecks[root.mountId] && <p>{rootChecks[root.mountId]}</p>}
          {sftp && root.root.protocol === "sftp" && (() => {
            const record = currentSftpRootCheck(sftpRootChecks[root.mountId], connection, root);
            return record ? <SftpRootCheckResult record={record} /> : null;
          })()}
          {ftps && root.root.protocol === "ftps" && (() => {
            const record = currentFtpsRootCheck(ftpsRootChecks[root.mountId], connection, root);
            return record ? <FtpsRootCheckResult record={record} /> : null;
          })()}
          {hdfsAvailable && connection.access.protocol === "hdfs" && root.root.protocol === "hdfs" && (() => {
            const record = currentHdfsRootCheck(hdfsRootChecks[root.mountId], connection, root);
            return record ? <HdfsRootCheckResult response={record} /> : null;
          })()}
          <div className="connections-sidebar__actions connections-sidebar__mount-actions">
            <button
              type="button"
              className="is-primary"
              disabled={busy !== null || rootSelectionInFlight || !remoteOperations || root.root.protocol !== connection.access.protocol}
              onClick={() => onOpenRoot(root.mountId)}
            >
              {canBindRootHere ? t("connections.openHere") : t("connections.openNewWindow")}
            </button>
            <ConnectionsActionMenu label={`${t("connections.pathActions")} · ${root.displayName}`} disabled={busy !== null}>
              <DropdownMenuItem disabled={!remoteOperations || root.root.protocol !== connection.access.protocol} className="connections-action-menu__item" onSelect={() => onCheckRoot(root)}>{t("connections.checkRoot")}</DropdownMenuItem>
              <DropdownMenuItem disabled={readOnly} className="connections-action-menu__item" onSelect={() => onEditMount(root.mountId)}>{t("connections.edit")}</DropdownMenuItem>
              <DropdownMenuSeparator className="connections-action-menu__separator" />
              <DropdownMenuItem disabled={readOnly} className="connections-action-menu__item is-danger" onSelect={() => onForgetMount(root.mountId)}>{t("connections.forget")}</DropdownMenuItem>
            </ConnectionsActionMenu>
          </div>
        </article>
      ))}
    </div>
  );
}

interface S3ConnectionDraft {
  protocol: "s3";
  displayName: string;
  endpoint: ConnectionEndpoint;
  addressing: ConnectionAddressing;
  transport: ConnectionTransport;
  credentialSource: CredentialSource;
  replaceCredential: boolean;
}

type ConnectionDraft = S3ConnectionDraft | HdfsConnectionFormDraft | SftpConnectionFormDraft | FtpsConnectionFormDraft;

type S3AccessConfig = Extract<ConnectionProjection["access"], { protocol: "s3" }>["config"];
type S3RootConfig = Extract<MountedRootProjection["root"], { protocol: "s3" }>["config"];

export function ConnectionAccessForm(props: ConnectionAccessFormProps) {
  const { t } = useI18n();
  const [newProtocol, setNewProtocol] = useState<"s3" | "hdfs" | "sftp" | "ftps">("s3");
  const access = props.connection?.access;
  const protocol = access?.protocol ?? newProtocol;
  if (protocol === "sftp" && !props.sftpAvailable) {
    return (
      <section className="connections-sidebar__route">
        <RouteHeader title={t("connections.editAccess")} onBack={props.onCancel} />
        <div className="connections-sidebar__notice" data-connection-protocol="sftp">
          <strong>{t("connections.sftp.optInTitle")}</strong>
          <span>{t("connections.sftp.optInMessage")}</span>
        </div>
      </section>
    );
  }
  if (protocol === "ftps" && !props.ftpsAvailable) {
    return (
      <section className="connections-sidebar__route">
        <RouteHeader title={t("connections.editAccess")} onBack={props.onCancel} />
        <div className="connections-sidebar__notice" data-connection-protocol="ftps">
          <strong>{t("connections.ftp.optInTitle")}</strong>
          <span>{t("connections.ftp.optInMessage")}</span>
        </div>
      </section>
    );
  }
  return (
    <section className="connections-sidebar__route">
      <RouteHeader title={props.mode === "create" ? t("connections.new") : t("connections.editAccess")} onBack={props.onCancel} />
      {props.mode === "create" && <Field label={t("connections.protocol")}>
        <select value={protocol} disabled={props.busy} onChange={(event) => setNewProtocol(
          event.target.value === "hdfs" ? "hdfs"
            : event.target.value === "sftp" && props.sftpAvailable ? "sftp"
              : event.target.value === "ftps" && props.ftpsAvailable ? "ftps"
                : "s3",
        )}>
          <option value="s3">{t("connections.protocolS3")}</option>
          <option value="hdfs">{t("connections.protocolHdfs")}</option>
          {props.sftpAvailable && <option value="sftp">{t("connections.protocolSftp")}</option>}
          {props.ftpsAvailable && <option value="ftps">{t("connections.protocolFtps")}</option>}
        </select>
      </Field>}
      {protocol === "ftps"
        ? <FtpsConnectionForm mode={props.mode} displayName={props.connection?.displayName}
            basis={props.connection ? {
              kind: "replaceFtpsConnectionAccess", expectedDocumentRevision: props.documentRevision,
              connectionId: props.connection.connectionId, expectedConnectionRevision: props.connection.connectionRevision,
            } : {
              kind: "createFtpsConnection", expectedDocumentRevision: props.documentRevision,
              presentationOrder: props.presentationOrder ?? 0,
            }}
            config={access?.protocol === "ftps" ? access.config : undefined}
            busy={props.busy} onCancel={props.onCancel} onSubmit={props.onSubmit} />
        : protocol === "sftp"
        ? <SftpConnectionForm mode={props.mode} displayName={props.connection?.displayName}
            basis={props.connection ? {
              kind: "replaceSftpConnectionAccess", expectedDocumentRevision: props.documentRevision,
              connectionId: props.connection.connectionId, expectedConnectionRevision: props.connection.connectionRevision,
            } : {
              kind: "createSftpConnection", expectedDocumentRevision: props.documentRevision,
              presentationOrder: props.presentationOrder ?? 0,
            }}
            config={access?.protocol === "sftp" ? access.config : undefined}
            busy={props.busy} onCancel={props.onCancel} onSubmit={props.onSubmit} />
        : protocol === "hdfs"
        ? <HdfsConnectionForm mode={props.mode} displayName={props.connection?.displayName}
            basis={props.connection ? {
              kind: "replaceHdfsConnectionAccess", expectedDocumentRevision: props.documentRevision,
              connectionId: props.connection.connectionId, expectedConnectionRevision: props.connection.connectionRevision,
            } : {
              kind: "createHdfsConnection", expectedDocumentRevision: props.documentRevision,
              presentationOrder: props.presentationOrder ?? 0,
            }}
            config={access?.protocol === "hdfs" ? access.config : undefined}
            busy={props.busy} onCancel={props.onCancel} onSubmit={props.onSubmit} />
        : <S3ConnectionAccessForm {...props} access={access?.protocol === "s3" ? access.config : undefined} />}
    </section>
  );
}

type ConnectionAccessFormProps = {
  mode: "create" | "edit";
  documentRevision: number;
  presentationOrder?: number;
  connection?: ConnectionProjection;
  busy: boolean;
  /** Whether the opt-in Storage Browser can create and edit SFTP (WP10b). */
  sftpAvailable?: boolean;
  /** Whether the opt-in Storage Browser can create and edit FTPS (WP11b). */
  ftpsAvailable?: boolean;
  onCancel(): void;
  onSubmit(draft: ConnectionDraft): void;
};

function S3ConnectionAccessForm({
  mode,
  connection,
  access: originalAccess,
  busy,
  onCancel,
  onSubmit,
}: {
  mode: "create" | "edit";
  connection?: ConnectionProjection;
  access?: S3AccessConfig;
  busy: boolean;
  onCancel(): void;
  onSubmit(draft: S3ConnectionDraft): void;
}) {
  const { t } = useI18n();
  const originalEndpoint = originalAccess?.endpoint ?? {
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
    originalAccess?.addressing ?? "pathStyle",
  );
  const [transport, setTransport] = useState<ConnectionTransport>(
    originalAccess?.transport ?? "httpsSystemTrust",
  );
  const [replaceCredential, setReplaceCredential] = useState(
    mode === "create" || connection?.availability === "missing",
  );
  const originalSource = connection?.credentialSource ?? { kind: "vaultStatic" as const };
  const [sourceKind, setSourceKind] = useState<CredentialSource["kind"]>(originalSource.kind);


  const submit = (event: FormEvent) => {
    event.preventDefault();
    const endpoint: ConnectionEndpoint = endpointKind === "awsRegional"
      ? { kind: "awsRegional", region }
      : { kind: "custom", baseUrl, signingRegion, defaultBucketRegion };
    const credentialSource: CredentialSource = { kind: sourceKind };
    onSubmit({
      protocol: "s3",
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
              <option value="vaultStatic">{t("connections.vaultStatic")}</option>
              <option value="anonymous">{t("connections.anonymous")}</option>
            </select>
          </Field>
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
  const content = sourceKind === "vaultStatic"
    ? {
        title: t("connections.nativeHandoffTitle"),
        message: t("connections.vaultGuidanceMessage"),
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

interface S3MountDraft {
  protocol: "s3";
  displayName: string;
  bucket: string;
  prefix: string;
  regionBinding: MountedRootRegionBinding;
}

export type MountDraft = S3MountDraft | HdfsMountFormDraft | SftpMountFormDraft | FtpsMountFormDraft;

type BucketRegionResolutionState =
  | { kind: "idle" }
  | { kind: "loading"; taskId: string; bucket: string }
  | { kind: "resolved"; region: string }
  | { kind: "failed"; message: string };

export function MountRootForm(props: MountRootFormProps) {
  const access = props.connection.access;
  const scope = props.mountedRoot?.root;
  if (access.protocol === "hdfs") {
    return <HdfsMountForm mountedRoot={props.mountedRoot} busy={props.busy}
      basis={{ expectedDocumentRevision: props.documentRevision, connectionId: props.connection.connectionId,
        expectedConnectionRevision: props.connection.connectionRevision, mountId: props.mountedRoot?.mountId }}
      onCancel={props.onCancel} onSubmit={props.onSubmit} />;
  }
  if (access.protocol === "sftp") {
    if (!props.sftpAvailable) return <SftpUnavailableForm onCancel={props.onCancel} />;
    return <SftpMountForm mountedRoot={props.mountedRoot} busy={props.busy}
      basis={{ expectedDocumentRevision: props.documentRevision, connectionId: props.connection.connectionId,
        expectedConnectionRevision: props.connection.connectionRevision, mountId: props.mountedRoot?.mountId }}
      onCancel={props.onCancel} onSubmit={props.onSubmit} />;
  }
  if (access.protocol === "ftps") {
    if (!props.ftpsAvailable) return <FtpsUnavailableForm onCancel={props.onCancel} />;
    return <FtpsMountForm mountedRoot={props.mountedRoot} busy={props.busy}
      basis={{ expectedDocumentRevision: props.documentRevision, connectionId: props.connection.connectionId,
        expectedConnectionRevision: props.connection.connectionRevision, mountId: props.mountedRoot?.mountId }}
      onCancel={props.onCancel} onSubmit={props.onSubmit} />;
  }
  if (scope?.protocol === "hdfs") return <HdfsUnavailableForm onCancel={props.onCancel} />;
  if (scope?.protocol === "sftp") return <SftpUnavailableForm onCancel={props.onCancel} />;
  if (scope?.protocol === "ftps") return <FtpsUnavailableForm onCancel={props.onCancel} />;
  return <S3MountRootForm {...props} access={access.config} mountedScope={scope?.config} />;
}

type MountRootFormProps = {
  documentRevision: number;
  connection: ConnectionProjection;
  mountedRoot?: MountedRootProjection;
  discovery: DiscoveryState;
  busy: boolean;
  sftpAvailable?: boolean;
  ftpsAvailable?: boolean;
  onCancel(): void;
  onDiscover(cursor?: string): void;
  onSubmit(draft: MountDraft, mountId?: string): void;
};

function S3MountRootForm({
  connection,
  access,
  mountedScope,
  mountedRoot,
  discovery,
  busy,
  onCancel,
  onDiscover,
  onSubmit,
}: {
  connection: ConnectionProjection;
  access: S3AccessConfig;
  mountedScope?: S3RootConfig;
  mountedRoot?: MountedRootProjection;
  discovery: DiscoveryState;
  busy: boolean;
  onCancel(): void;
  onDiscover(cursor?: string): void;
  onSubmit(draft: S3MountDraft, mountId?: string): void;
}) {
  const { t } = useI18n();
  const [displayName, setDisplayName] = useState(mountedRoot?.displayName ?? "");
  const [bucket, setBucket] = useState(mountedScope?.bucket ?? "");
  const [prefix, setPrefix] = useState(mountedScope?.prefix ?? "");
  const [regionMode, setRegionMode] = useState<MountedRootRegionBinding["kind"]>(
    mountedScope?.regionBinding.kind ?? "connectionDefault",
  );
  const [region, setRegion] = useState(
    mountedScope?.regionBinding.kind === "fixed"
      ? mountedScope.regionBinding.region
      : endpointDefaultRegion(access.endpoint),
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
      protocol: "s3",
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
      {access.endpoint.kind === "awsRegional" && (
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

function ConnectionsActionMenu({ label, disabled, children }: {
  label: string;
  disabled: boolean;
  children: React.ReactNode;
}) {
  return (
    <DropdownMenu label={label} contentClassName="connections-action-menu" trigger={(
      <button type="button" className="connections-sidebar__more" aria-label={label} title={label} disabled={disabled}>
        <WorkbenchIcon name="more" />
      </button>
    )}>
      {children}
    </DropdownMenu>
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

function HdfsUnavailableNotice() {
  const { t } = useI18n();
  return (
    <div className="connections-sidebar__notice" data-connection-protocol="hdfs">
      <strong>{t("connections.hdfsSavedTitle")}</strong>
      <span>{t("connections.hdfsSavedMessage")}</span>
    </div>
  );
}

function HdfsUnavailableForm({ onCancel }: { onCancel(): void }) {
  const { t } = useI18n();
  return (
    <section className="connections-sidebar__route">
      <RouteHeader title={t("connections.hdfsSavedTitle")} onBack={onCancel} />
      <HdfsUnavailableNotice />
    </section>
  );
}

function connectionEndpointLabel(connection: ConnectionProjection): string {
  if (connection.access.protocol === "s3") return endpointLabel(connection.access.config.endpoint);
  if (connection.access.protocol === "sftp") return sftpLocationLabel(connection, "");
  if (connection.access.protocol === "ftps") return ftpsLocationLabel(connection, "");
  const { host, port } = connection.access.config.nameNode.endpoint;
  return `hdfs://${host.includes(":") ? `[${host}]` : host}:${port}`;
}

function mountedRootLabel(root: MountedRootProjection): string {
  if (root.root.protocol === "hdfs" || root.root.protocol === "sftp" || root.root.protocol === "ftps") {
    return root.root.config.absolutePath;
  }
  const { bucket, prefix } = root.root.config;
  return `s3://${bucket}${prefix ? `/${prefix}` : ""}`;
}

function SftpUnavailableForm({ onCancel }: { onCancel(): void }) {
  const { t } = useI18n();
  return (
    <section className="connections-sidebar__route">
      <RouteHeader title={t("connections.sftp.optInTitle")} onBack={onCancel} />
      <div className="connections-sidebar__notice" data-connection-protocol="sftp">
        <span>{t("connections.sftp.optInMessage")}</span>
      </div>
    </section>
  );
}

function FtpsUnavailableForm({ onCancel }: { onCancel(): void }) {
  const { t } = useI18n();
  return (
    <section className="connections-sidebar__route">
      <RouteHeader title={t("connections.ftp.optInTitle")} onBack={onCancel} />
      <div className="connections-sidebar__notice" data-connection-protocol="ftps">
        <span>{t("connections.ftp.optInMessage")}</span>
      </div>
    </section>
  );
}
