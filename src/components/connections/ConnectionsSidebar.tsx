import { Fragment, useLayoutEffect, useRef, useState, type ComponentProps, type ReactNode } from "react";
import { isTauri } from "../../api/realm";
import { BUILD_REMOTE_SOURCES } from "../../buildSelection";
import type { ConnectionMutation, ConnectionProjection, ConnectionRegistryRuntime, ConnectionRegistrySnapshot, MountedRootProjection, PortableSettingsTransferResponse } from "../../generated/wire/types";
import { useI18n, type MessageKey } from "../../i18n";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { CredentialVaultControls } from "./CredentialVaultControls";
import { HdfsConnectionForm, HdfsMountedRootForm } from "./HdfsConnectionForm";
import { HdfsCheckResult } from "./HdfsCheckResult";
import { HdfsRootCheckResult } from "./HdfsRootCheckResult";
import { S3ConnectionForm, S3MountedRootForm } from "./S3ConnectionForm";
import { SftpConnectionForm, SftpMountedRootForm } from "./SftpConnectionForm";
import { SftpConnectionCheckControl, SftpPathCheckControl, SftpTrustPanel } from "./SftpTrustPanel";
import { FtpsConnectionForm, FtpsMountedRootForm } from "./FtpsConnectionForm";
import { FtpsConnectionCheckControl, FtpsPathCheckControl, FtpsTrustPanel } from "./FtpsTrustPanel";
import type { ConnectionsRoute } from "./connectionsState";
import { useConnectionsRegistry } from "./useConnectionsRegistry";
import { useCredentialVault } from "./useCredentialVault";
import { useHdfsChecks } from "./useHdfsChecks";

const PROTOCOL_LABELS: Record<ConnectionProjection["access"]["protocol"], MessageKey> = {
  s3: "connections.protocolS3",
  hdfs: "connections.protocolHdfs",
  sftp: "connections.protocolSftp",
  ftps: "connections.protocolFtps",
};

type BrowseProtocol = Extract<ConnectionProjection["access"]["protocol"], "hdfs" | "s3" | "sftp">;

export function ConnectionsSidebar({ visible, openingRoot, openMountedRoot }: {
  visible: boolean;
  openingRoot: boolean;
  openMountedRoot(mountId: string, expectedDocumentRevision: number, protocol: BrowseProtocol): Promise<void>;
}) {
  const { t } = useI18n();
  const { state, registry, latestDocumentRevision, go, refresh, submit, recover, transferSettings, transferResult } = useConnectionsRegistry(visible);
  const checks = useHdfsChecks();
  const { route, runtime } = state;
  const busy = state.busy || checks.pending !== null || openingRoot;
  const browser = !isTauri();
  const sidebar = useRef<HTMLDivElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const connectionId = "connectionId" in route ? route.connectionId : undefined;
  const mountId = "mountId" in route ? route.mountId : undefined;
  const connection = registry?.connections.find((item) => item.connectionId === connectionId);
  const mounts = registry?.mountedRoots.filter((item) => item.connectionId === connectionId) ?? [];
  const mount = mounts.find((item) => item.mountId === mountId);
  const routeKey = [route.kind, connectionId, mountId].join("/");
  const lastRoute = useRef(routeKey);
  useLayoutEffect(() => {
    if (!visible || routeKey === lastRoute.current) return;
    lastRoute.current = routeKey;
    if (body.current) body.current.scrollTop = 0;
    if (sidebar.current) sidebar.current.scrollTop = 0;
    sidebar.current?.querySelector<HTMLElement>("[data-connections-route-heading]")?.focus();
  }, [routeKey, visible]);

  const backToList = () => go({ kind: "list" });
  const backToConnection = () => connection ? go({ kind: "detail", connectionId: connection.connectionId }) : backToList();
  const form = { documentRevision: registry?.documentRevision ?? 0, disabled: browser || busy, busy, submit };
  let content: ReactNode = null;
  if (!registry) {
    content = <RegistryStatus runtime={runtime} busy={busy} recover={recover} />;
  } else if (route.kind === "list") {
    content = <ConnectionList connections={registry.connections} go={go} />;
  } else if (route.kind === "create") {
    content = <>
      <RouteHeader title={t("connections.new")} back={backToList} busy={busy} />
      <NewConnectionForm {...form} />
    </>;
  } else if (route.kind === "portable") {
    content = <>
      <RouteHeader title={t("connections.portableSettings")} back={backToList} busy={busy} />
      <PortableSettings registry={registry} disabled={form.disabled} transfer={transferSettings} result={transferResult} />
    </>;
  } else if (connection) {
    switch (route.kind) {
      case "detail":
        content = <ConnectionDetail connection={connection} mounts={mounts} documentRevision={registry.documentRevision}
          latestDocumentRevision={latestDocumentRevision} go={go} back={backToList} busy={busy} checks={checks}
          openMount={browser ? undefined : (id, protocol) => openMountedRoot(id, registry.documentRevision, protocol)} />;
        break;
      case "access":
        content = <>
          <RouteHeader title={t(connection.access.protocol === "s3" ? "connections.editS3"
            : connection.access.protocol === "sftp" ? "connections.sftp.configuration"
            : connection.access.protocol === "ftps" ? "connections.ftp.configuration"
            : connection.availability === "updateRequired" ? "connections.hdfsUpgrade" : "connections.editHdfs")} back={backToConnection} busy={busy} />
          {connection.access.protocol === "s3" ? <S3ConnectionForm key={routeKey} connection={connection} {...form} />
            : connection.access.protocol === "sftp" ? <SftpConnectionForm key={routeKey} connection={connection} {...form} />
            : connection.access.protocol === "ftps" ? <FtpsConnectionForm key={routeKey} connection={connection} {...form} />
            : <HdfsConnectionForm key={routeKey} connection={connection} {...form} />}
        </>;
        break;
      case "mount":
        content = <>
          <RouteHeader title={t(mount ? "connections.editMount" : "connections.addMount")} back={backToConnection} busy={busy} />
          {connection.access.protocol === "s3" ? <S3MountedRootForm key={routeKey} connectionId={connection.connectionId} mount={mount} {...form} />
            : connection.access.protocol === "sftp" ? <SftpMountedRootForm key={routeKey} connectionId={connection.connectionId} mount={mount} {...form} />
            : connection.access.protocol === "ftps" ? <FtpsMountedRootForm key={routeKey} connectionId={connection.connectionId} mount={mount} {...form} />
            : <HdfsMountedRootForm key={routeKey} connectionId={connection.connectionId} mount={mount} {...form} />}
        </>;
        break;
      case "delete":
        content = <>
          <RouteHeader title={t("connections.deleteConfirmTitle")} back={backToConnection} busy={busy} />
          <Confirm key={routeKey} {...form} label="connections.delete" detail="connections.deleteSavedConfirm"
            mutation={{ kind: "deleteConnection", connectionId: connection.connectionId, expectedConnectionRevision: connection.connectionRevision }} />
        </>;
        break;
      case "forget":
        content = <>
          <RouteHeader title={t("connections.forgetConfirmTitle")} back={backToConnection} busy={busy} />
          <Confirm key={routeKey} {...form} label="connections.forget" detail="connections.forgetSavedConfirm"
            mutation={{ kind: "forgetMountedRoot", mountId: route.mountId }} />
        </>;
        break;
    }
  }

  return <div className="connections-sidebar" ref={sidebar} aria-busy={busy}>
    <header className="connections-sidebar__header">
      <div><h2 tabIndex={-1} data-connections-route-heading={route.kind === "list" ? "" : undefined}>{t("connections.title")}</h2></div>
      <div className="connections-sidebar__header-actions">
        <button type="button" disabled={busy || !registry} onClick={() => go({ kind: "portable" })}
          title={t("connections.portableSettings")} aria-label={t("connections.portableSettings")}>
          <WorkbenchIcon name="more" />
        </button>
        <button type="button" disabled={busy} onClick={() => void refresh()} title={t("connections.refresh")} aria-label={t("connections.refresh")}>
          <WorkbenchIcon name="refresh" />
        </button>
        <button type="button" disabled={busy || !registry || registry.connections.length >= 256}
          onClick={() => go({ kind: "create" })} title={t("connections.new")} aria-label={t("connections.new")}>
          <WorkbenchIcon name="add" />
        </button>
      </div>
    </header>
    <div className="connections-sidebar__body" ref={body}>
      {visible && (runtime?.kind === "ready" || runtime?.kind === "recoveryRequired") &&
        <VaultSection native={!browser} busy={busy} />}
      {state.failure && <p className="connections-sidebar__notice is-error" role="alert">{t(state.failure)}</p>}
      {state.notice && <p className="connections-sidebar__notice" role="status">{t(state.notice)}</p>}
      {content}
    </div>
    {browser && <footer className="connections-sidebar__footer">{t("connections.browserPreview")}</footer>}
  </div>;
}

function NewConnectionForm(props: ComponentProps<typeof HdfsConnectionForm>) {
  const { t } = useI18n();
  const [protocol, setProtocol] = useState<BrowseProtocol | "ftps">("hdfs");
  return <>
    <div className="connections-sidebar__route connections-sidebar__form">
      <label>{t("connections.protocol")}<select value={protocol} disabled={props.disabled}
        onChange={(event) => {
          const next = event.target.value;
          setProtocol(next === "s3" || next === "sftp" || next === "ftps" ? next : "hdfs");
        }}>
        <option value="hdfs">{t("connections.protocolHdfs")}</option>
        <option value="s3">{t("connections.protocolS3")}</option>
        {BUILD_REMOTE_SOURCES && <option value="sftp">{t("connections.protocolSftp")}</option>}
        {BUILD_REMOTE_SOURCES && <option value="ftps">{t(PROTOCOL_LABELS.ftps)}</option>}
      </select></label>
    </div>
    {protocol === "s3" ? <S3ConnectionForm {...props} />
      : protocol === "sftp" ? <SftpConnectionForm {...props} />
      : protocol === "ftps" ? <FtpsConnectionForm {...props} />
      : <HdfsConnectionForm {...props} />}
  </>;
}

function VaultSection({ native, busy }: { native: boolean; busy: boolean }) {
  const vault = useCredentialVault();
  return <CredentialVaultControls vault={vault.vault} native={native} busy={busy || vault.busy}
    failure={vault.failure} notice={vault.notice} onManage={vault.manage} onRefresh={vault.refresh} />;
}

function PortableSettings({ registry, disabled, transfer, result }: {
  registry: ConnectionRegistrySnapshot;
  disabled: boolean;
  transfer(action: "export" | "import", revision: number): Promise<void>;
  result: PortableSettingsTransferResponse | null;
}) {
  const { t, formats } = useI18n();
  const [importRevision, setImportRevision] = useState<number | null>(null);
  const containsV2 = registry.connections.some(({ access }) => access.protocol === "hdfs" && "nameNodes" in access.config);
  const revision = registry.documentRevision;
  const stale = importRevision !== null && revision !== importRevision;
  const notice = result?.kind === "exported" ? t("connections.exported", { revision: formats.number(result.documentRevision) })
    : result?.kind === "imported" ? t("connections.imported", { count: formats.number(result.connectionCount) }) : null;
  return <div className="connections-sidebar__route">
    <p className="connections-sidebar__empty-copy">{t("connections.portableSafeMessage")}</p>
    {containsV2 && <p className="connections-sidebar__notice is-warning">{t("connections.portableSettingsHdfsV2")}</p>}
    {notice && <p className="connections-sidebar__notice" role="status">{notice}</p>}
    {importRevision === null ? <div className="connections-sidebar__actions">
      <button type="button" disabled={disabled || containsV2} onClick={() => void transfer("export", revision)}>{t("connections.export")}</button>
      <button type="button" disabled={disabled} onClick={() => setImportRevision(revision)}>{t("connections.import")}</button>
    </div> : <>
      <div className="connections-sidebar__notice is-warning">
        <strong>{t("connections.importWarningTitle")}</strong>
        <span>{t(stale ? "connections.hdfsDraftStale" : "connections.importWarningMessage")}</span>
      </div>
      <div className="connections-sidebar__actions">
        <button type="button" disabled={disabled} onClick={() => setImportRevision(null)}>{t("connections.cancel")}</button>
        <button type="button" className="is-danger" disabled={disabled || stale} onClick={() => {
          setImportRevision(null);
          void transfer("import", importRevision);
        }}>{t("connections.import")}</button>
      </div>
    </>}
  </div>;
}

function RouteHeader({ title, back, busy }: { title: string; back(): void; busy: boolean }) {
  const { t } = useI18n();
  return <header className="connections-sidebar__route-header connections-sidebar__inset-heading">
    <button type="button" disabled={busy} aria-label={t("connections.back")} title={t("connections.back")} onClick={back}>
      <WorkbenchIcon name="chevronLeft" />
    </button>
    <h3 tabIndex={-1} data-connections-route-heading title={title}>{title}</h3>
  </header>;
}

function RegistryStatus({ runtime, busy, recover }: {
  runtime: ConnectionRegistryRuntime | null;
  busy: boolean;
  recover(revision: number): void;
}) {
  const { t, formats } = useI18n();
  let message: string;
  switch (runtime?.kind) {
    case "secondProcessLock": message = t("connections.secondProcess"); break;
    case "unsupportedVersion": message = t("connections.unsupportedVersion", { version: formats.number(runtime.schemaVersion) }); break;
    case "recoveryRequired": message = t("connections.recoveryRequired", { revision: formats.number(runtime.documentRevision) }); break;
    case "damaged": message = t("connections.damaged"); break;
    case "unavailable": message = t("connections.registrySettingsUnavailable"); break;
    default: message = t("connections.loading");
  }
  return <div className="connections-sidebar__state" role="status">
    <p>{message}</p>
    {runtime?.kind === "recoveryRequired" && <button type="button" disabled={busy}
      onClick={() => recover(runtime.documentRevision)}>{t(busy ? "connections.recovering" : "connections.recover")}</button>}
  </div>;
}

function ConnectionList({ connections, go }: {
  connections: readonly ConnectionProjection[];
  go(route: ConnectionsRoute): void;
}) {
  const { t } = useI18n();
  if (connections.length === 0) {
    return <div className="connections-sidebar__state">
      <WorkbenchIcon name="connections" />
      <strong>{t("connections.emptyTitle")}</strong>
      <p>{t("connections.emptyMessage")}</p>
    </div>;
  }
  return <div className="connections-sidebar__list" role="list">
    {connections.map((connection) => <div key={connection.connectionId} role="listitem">
      <button type="button" className="connections-sidebar__connection-row"
        onClick={() => go({ kind: "detail", connectionId: connection.connectionId })}>
        <span className="connections-sidebar__connection-icon"><WorkbenchIcon name="connections" /></span>
        <span className="connections-sidebar__connection-copy">
          <strong title={connection.displayName}>{connection.displayName}</strong>
          <small>{t(PROTOCOL_LABELS[connection.access.protocol])}</small>
          {connection.availability === "updateRequired" && <span>{t("connections.hdfsUpdateRequired")}</span>}
        </span>
        <WorkbenchIcon name="chevron" />
      </button>
    </div>)}
  </div>;
}

function ConnectionDetail({ connection, mounts, documentRevision, latestDocumentRevision, go, back, busy, checks, openMount }: {
  connection: ConnectionProjection;
  mounts: readonly MountedRootProjection[];
  documentRevision: number;
  latestDocumentRevision: number;
  go(route: ConnectionsRoute): void;
  back(): void;
  busy: boolean;
  checks: ReturnType<typeof useHdfsChecks>;
  openMount?(mountId: string, protocol: BrowseProtocol): Promise<void>;
}) {
  const { t, formats } = useI18n();
  const { connectionId, connectionRevision, access, availability } = connection;
  const supported = availability === "unchecked";
  const upgrade = availability === "updateRequired";
  const config = access.protocol === "hdfs" ? access.config : undefined;
  const s3 = access.protocol === "s3" ? access.config : undefined;
  const sftp = access.protocol === "sftp" ? access.config : undefined;
  const ftps = access.protocol === "ftps" ? access.config : undefined;
  const nodes = config ? ("nameNodes" in config ? config.nameNodes : [config.nameNode]) : [];
  const user = config && "authentication" in config && config.authentication.kind === "simple" ? config.authentication.userName : undefined;
  const client = config && "authentication" in config && config.authentication.kind === "kerberos"
    ? config.authentication.clientPrincipal
    : undefined;
  const checked = checks.connection?.connectionId === connectionId && checks.connection.connectionRevision === connectionRevision
    ? checks.connection : undefined;
  const pending = checks.pending?.connectionId === connectionId ? checks.pending : undefined;
  return <>
    <RouteHeader title={connection.displayName} back={back} busy={busy} />
    <div className="connections-sidebar__route">
      <dl className="connections-sidebar__definition">
        <div><dt>{t("connections.protocol")}</dt><dd>{t(PROTOCOL_LABELS[access.protocol])}</dd></div>
        {s3 && <>
          <div><dt>{t("connections.endpoint")}</dt>
            <dd className="connections-sidebar__long-value">{s3.endpoint.kind === "custom" ? s3.endpoint.baseUrl : s3.endpoint.region}</dd></div>
          <div><dt>{t("connections.transport")}</dt><dd>{t(s3.transport === "httpCleartext"
            ? "connections.httpCleartext" : "connections.httpsSystemTrust")}</dd></div>
          <div><dt>{t("connections.credential")}</dt><dd>{t(connection.credentialSource.kind === "vaultStatic"
            ? "connections.vaultStatic" : "connections.anonymous")}</dd></div>
        </>}
        {sftp && <>
          <div><dt>{t("connections.endpoint")}</dt><dd className="connections-sidebar__long-value">
            {sftp.host.includes(":") ? `[${sftp.host}]:${sftp.port}` : `${sftp.host}:${sftp.port}`}
          </dd></div>
          <div><dt>{t("connections.sftp.username")}</dt><dd className="connections-sidebar__long-value">{sftp.username}</dd></div>
          <div><dt>{t("connections.sftp.authentication")}</dt><dd>{t(sftp.authentication === "password"
            ? "connections.sftp.methodPassword" : "connections.sftp.methodPrivateKey")}</dd></div>
        </>}
        {ftps && <>
          <div><dt>{t("connections.endpoint")}</dt><dd className="connections-sidebar__long-value">
            {ftps.host.includes(":") ? `[${ftps.host}]:${ftps.port}` : `${ftps.host}:${ftps.port}`}
          </dd></div>
          <div><dt>{t("connections.ftp.mode")}</dt><dd>{t(ftps.mode === "explicit"
            ? "connections.ftp.modeExplicit" : "connections.ftp.modeImplicit")}</dd></div>
          <div><dt>{t("connections.ftp.username")}</dt><dd className="connections-sidebar__long-value">{ftps.username}</dd></div>
        </>}
        {user && <div><dt>{t("connections.hdfsUserName")}</dt><dd className="connections-sidebar__long-value">{user}</dd></div>}
        {client && <div><dt>{t("connections.hdfsClientPrincipal")}</dt><dd className="connections-sidebar__long-value">{client}</dd></div>}
        {nodes.map(({ endpoint, servicePrincipal }, index) => <Fragment key={`${endpoint.host}:${endpoint.port}`}>
          <div>
            <dt>{nodes.length === 1 ? t("connections.hdfsNameNode") : t("connections.hdfsNameNodeRow", { index: formats.number(index + 1) })}</dt>
            <dd className="connections-sidebar__long-value">{t("connections.hdfsEndpointValue", { host: endpoint.host.includes(":") ? "[" + endpoint.host + "]" : endpoint.host, port: endpoint.port })}</dd>
          </div>
          {client && servicePrincipal && <div><dt>{t("connections.hdfsServicePrincipal")}</dt><dd className="connections-sidebar__long-value">{servicePrincipal}</dd></div>}
        </Fragment>)}
      </dl>
      {!supported && <div className={upgrade ? "connections-sidebar__notice is-warning" : "connections-sidebar__notice"}>
        <span>{t(upgrade ? "connections.hdfsUpdateRequired" : "connections.unsupportedProtocol")}</span>
      </div>}
      <div className="connections-sidebar__actions">
        {supported && access.protocol === "hdfs" && <button type="button" className="is-primary" disabled={busy}
          onClick={() => void checks.run({ kind: "connection", connectionId, connectionRevision })}>{t("connections.check")}</button>}
        {(supported || upgrade || client) && <button type="button" className={upgrade ? "is-primary" : undefined} disabled={busy}
          onClick={() => go({ kind: "access", connectionId })}>{t(s3 ? "connections.editS3"
            : sftp ? "connections.sftp.configuration" : ftps ? "connections.ftp.configuration"
            : upgrade ? "connections.hdfsUpgrade" : "connections.editHdfs")}</button>}
        {((!sftp && !ftps) || supported) && <button type="button" disabled={busy} onClick={() => go({ kind: "delete", connectionId })}>{t("connections.delete")}</button>}
      </div>
      {sftp && supported && openMount && <SftpConnectionCheckControl
        key={`check/${connectionId}/${connectionRevision}/${documentRevision}`}
        connectionId={connectionId} connectionRevision={connectionRevision} revision={documentRevision} disabled={busy} />}
      {sftp && supported && openMount && <SftpTrustPanel key={`${connectionId}/${connectionRevision}/${documentRevision}`}
        connectionId={connectionId} host={sftp.host} port={sftp.port} revision={documentRevision} disabled={busy} />}
      {ftps && supported && openMount && <FtpsConnectionCheckControl
        key={`check/${connectionId}/${connectionRevision}/${documentRevision}`}
        connectionId={connectionId} connectionRevision={connectionRevision} revision={documentRevision} disabled={busy} />}
      {ftps && supported && openMount && <FtpsTrustPanel key={`${connectionId}/${connectionRevision}/${documentRevision}`}
        connectionId={connectionId} host={ftps.host} port={ftps.port} mode={ftps.mode} revision={documentRevision} disabled={busy} />}
      {pending?.kind === "connection" ? <CheckProgress checks={checks} /> : supported && checked && <HdfsCheckResult response={checked} />}
      {checks.failed?.connectionId === connectionId && checks.failed.connectionRevision === connectionRevision
        && (checks.failed.kind === "connection" || checks.failed.expectedDocumentRevision === latestDocumentRevision)
        && <p className="connections-sidebar__notice is-error" role="alert">{t("connections.hdfs.check.failure.internal")}</p>}
      <div className="connections-sidebar__section-heading connections-sidebar__mounted-heading">
        <div><strong>{t("connections.mountedRoots")}</strong>
          {mounts.length > 0 && <span>{t("connections.mountCount", { count: formats.number(mounts.length) })}</span>}</div>
        {supported && <button type="button" disabled={busy || mounts.length >= 32}
          onClick={() => go({ kind: "mount", connectionId })}>{t("connections.addMount")}</button>}
      </div>
      {mounts.length === 0 && <p className="connections-sidebar__empty-copy">{t("connections.noMounts")}</p>}
      {mounts.map((mount) => {
        const config = mount.root.config;
        const path = "absolutePath" in config ? config.absolutePath : [config.bucket, config.prefix].filter(Boolean).join("/");
        const checked = checks.root?.mountId === mount.mountId && checks.root.connectionId === connectionId
          && checks.root.connectionRevision === connectionRevision && checks.root.absolutePath === path
          && checks.root.documentRevision === latestDocumentRevision ? checks.root : undefined;
        return <article key={mount.mountId} className="connections-sidebar__mount">
          <header><div><strong title={mount.displayName}>{mount.displayName}</strong><code title={path}>{path}</code></div></header>
          <div className="connections-sidebar__actions">
            {supported && mount.root.protocol === "hdfs" && <>
              <button type="button" disabled={busy || !openMount}
                aria-label={t("connections.hdfs.openPathNamed", { name: mount.displayName })}
                onClick={() => void openMount?.(mount.mountId, "hdfs")}>{t("connections.openHere")}</button>
              <button type="button" disabled={busy} aria-label={t("connections.hdfs.checkPathNamed", { name: mount.displayName })}
                onClick={() => void checks.run({ kind: "root", connectionId, connectionRevision, mountId: mount.mountId,
                  absolutePath: path, expectedDocumentRevision: documentRevision })}>{t("connections.checkRoot")}</button>
            </>}
            {supported && mount.root.protocol === "s3" && <button type="button" disabled={busy || !openMount}
              aria-label={t("connections.openPathNamed", { name: mount.displayName })}
              onClick={() => void openMount?.(mount.mountId, "s3")}>{t("connections.openHere")}</button>}
            {supported && mount.root.protocol === "sftp" && <button type="button" disabled={busy || !openMount}
              aria-label={t("connections.openPathNamed", { name: mount.displayName })}
              onClick={() => void openMount?.(mount.mountId, "sftp")}>{t("connections.openHere")}</button>}
            {supported && <button type="button" disabled={busy} aria-label={t("connections.editMountNamed", { name: mount.displayName })}
              onClick={() => go({ kind: "mount", connectionId, mountId: mount.mountId })}>{t("connections.edit")}</button>}
            {((mount.root.protocol !== "sftp" && mount.root.protocol !== "ftps") || supported) && <button type="button" disabled={busy} aria-label={t("connections.forgetMountNamed", { name: mount.displayName })}
              onClick={() => go({ kind: "forget", connectionId, mountId: mount.mountId })}>{t("connections.forget")}</button>}
          </div>
          {supported && openMount && mount.root.protocol === "sftp" && <SftpPathCheckControl
            key={`${connectionRevision}/${documentRevision}/${mount.mountId}`} mountId={mount.mountId}
            path={path} connectionRevision={connectionRevision} revision={documentRevision} disabled={busy} />}
          {supported && openMount && mount.root.protocol === "ftps" && <FtpsPathCheckControl
            key={`${connectionRevision}/${documentRevision}/${mount.mountId}`} mountId={mount.mountId}
            path={path} connectionRevision={connectionRevision} revision={documentRevision} disabled={busy} />}
          {pending?.kind === "root" && pending.mountId === mount.mountId ? <CheckProgress checks={checks} />
            : supported && checked && <HdfsRootCheckResult response={checked} />}
        </article>;
      })}
    </div>
  </>;
}

function CheckProgress({ checks }: { checks: ReturnType<typeof useHdfsChecks> }) {
  const { t } = useI18n();
  return <div className="connections-sidebar__actions">
    <span className="connections-sidebar__empty-copy" role="status">{t(checks.canceling ? "connections.hdfs.check.canceling" : "connections.checking")}</span>
    <button type="button" disabled={checks.canceling} onClick={() => void checks.cancel()}>{t("connections.cancel")}</button>
  </div>;
}

function Confirm({ documentRevision, disabled, label, detail, mutation, submit }: {
  documentRevision: number;
  disabled: boolean;
  label: MessageKey;
  detail: MessageKey;
  mutation: ConnectionMutation;
  submit(revision: number, action: ConnectionMutation): void;
}) {
  const { t } = useI18n();
  const [revision] = useState(documentRevision);
  const stale = revision !== documentRevision;
  return <div className="connections-sidebar__confirmation">
    <p>{t(detail)}</p>
    {stale && <p role="alert">{t("connections.hdfsDraftStale")}</p>}
    <div className="connections-sidebar__actions">
      <button type="button" className="is-danger" disabled={disabled || stale} onClick={() => submit(revision, mutation)}>{t(label)}</button>
    </div>
  </div>;
}
