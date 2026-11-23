import { useState, type FormEvent } from "react";
import { utf8ByteLength } from "../../api/wire";
import type {
  ConnectionMutation, ConnectionProjection, MountedRootProjection, RegionBinding,
  S3ConnectionAccess, S3CredentialChange, S3MountedRootV1,
} from "../../generated/wire/types";
import { useI18n } from "../../i18n";

interface FormControls {
  documentRevision: number;
  disabled: boolean;
  busy: boolean;
  submit(revision: number, mutation: ConnectionMutation): void;
}

const REGION = /^[A-Za-z0-9._-]{1,128}$/;

export function S3ConnectionForm({
  connection, documentRevision, disabled, busy, submit,
}: FormControls & { connection?: ConnectionProjection }) {
  const { t } = useI18n();
  const previous = connection?.access.protocol === "s3" ? connection.access.config : undefined;
  const previousAws = previous?.endpoint.kind === "awsRegional" ? previous.endpoint : undefined;
  const previousCustom = previous?.endpoint.kind === "custom" ? previous.endpoint : undefined;
  const [revision] = useState(documentRevision);
  const [name, setName] = useState(connection?.displayName ?? "");
  const [custom, setCustom] = useState(previousCustom !== undefined);
  const [region, setRegion] = useState(previousAws?.region ?? "us-east-1");
  const [baseUrl, setBaseUrl] = useState(previousCustom?.baseUrl ?? "");
  const [signingRegion, setSigningRegion] = useState(previousCustom?.signingRegion ?? "us-east-1");
  const [defaultRegion, setDefaultRegion] = useState(previousCustom?.defaultBucketRegion ?? "us-east-1");
  const [transport, setTransport] = useState<S3ConnectionAccess["transport"]>(previous?.transport ?? "httpsSystemTrust");
  const [addressing, setAddressing] = useState<S3ConnectionAccess["addressing"]>(previous?.addressing ?? "virtualHostedStyle");
  const [credential, setCredential] = useState<S3CredentialChange>(connection ? "keepCurrent" : "vaultStatic");
  const stale = revision !== documentRevision;
  const allowed = !disabled && !stale && validName(name)
    && (custom ? validOrigin(baseUrl, transport) && REGION.test(signingRegion) && REGION.test(defaultRegion) : REGION.test(region));

  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!allowed) return;
    const config: S3ConnectionAccess = {
      endpoint: custom ? { kind: "custom", baseUrl, signingRegion, defaultBucketRegion: defaultRegion } : { kind: "awsRegional", region },
      addressing,
      transport,
    };
    submit(revision, connection ? {
      kind: "updateS3Connection",
      connectionId: connection.connectionId,
      expectedConnectionRevision: connection.connectionRevision,
      displayName: name,
      config,
      credential,
    } : { kind: "createS3Connection", displayName: name, config, credential });
  }

  return <form className="connections-sidebar__route connections-sidebar__form" onSubmit={save}>
    <label>{t("connections.name")}<input value={name} onChange={(event) => setName(event.target.value)} maxLength={256} disabled={disabled} required /></label>
    <label>{t("connections.endpointType")}<select value={custom ? "custom" : "awsRegional"} disabled={disabled}
      onChange={(event) => {
        const selectedCustom = event.target.value === "custom";
        setCustom(selectedCustom);
        if (!previous) setAddressing(selectedCustom ? "pathStyle" : "virtualHostedStyle");
      }}>
      <option value="awsRegional">{t("connections.awsRegional")}</option>
      <option value="custom">{t("connections.customEndpoint")}</option>
    </select></label>
    {custom ? <>
      <label>{t("connections.baseUrl")}<input value={baseUrl} onChange={(event) => setBaseUrl(event.target.value)}
        maxLength={2048} spellCheck={false} disabled={disabled} required /></label>
      <label>{t("connections.signingRegion")}<input value={signingRegion}
        onChange={(event) => setSigningRegion(event.target.value)} maxLength={128} spellCheck={false} disabled={disabled} required /></label>
      <label>{t("connections.defaultBucketRegion")}<input value={defaultRegion}
        onChange={(event) => setDefaultRegion(event.target.value)} maxLength={128} spellCheck={false} disabled={disabled} required /></label>
    </> : <label>{t("connections.region")}<input value={region} onChange={(event) => setRegion(event.target.value)}
      maxLength={128} spellCheck={false} disabled={disabled} required /></label>}
    <label>{t("connections.addressing")}<select value={addressing} disabled={disabled}
      onChange={(event) => setAddressing(event.target.value === "pathStyle" ? "pathStyle" : "virtualHostedStyle")}>
      <option value="virtualHostedStyle">{t("connections.virtualHostedStyle")}</option>
      <option value="pathStyle">{t("connections.pathStyle")}</option>
    </select></label>
    <label>{t("connections.transport")}<select value={transport} disabled={disabled}
      onChange={(event) => setTransport(event.target.value === "httpCleartext" ? "httpCleartext" : "httpsSystemTrust")}>
      <option value="httpsSystemTrust">{t("connections.httpsSystemTrust")}</option>
      <option value="httpCleartext">{t("connections.httpCleartext")}</option>
    </select></label>
    {transport === "httpCleartext" && <p className="connections-sidebar__notice is-warning">{t("connections.cleartextMessage")}</p>}
    <label>{t("connections.credentialSource")}<select value={credential} disabled={disabled}
      onChange={(event) => setCredential(event.target.value === "anonymous" ? "anonymous"
        : event.target.value === "keepCurrent" ? "keepCurrent" : "vaultStatic")}>
      {connection && <option value="keepCurrent">{t("connections.keepCredential")}</option>}
      <option value="vaultStatic">{t("connections.vaultStatic")}</option>
      <option value="anonymous">{t("connections.anonymous")}</option>
    </select></label>
    {credential === "vaultStatic" && <p className="connections-sidebar__empty-copy">{t("connections.vaultGuidanceMessage")}</p>}
    {stale && <p role="alert" className="connections-sidebar__notice is-warning">{t("connections.staleSettingsDocument")}</p>}
    <div className="connections-sidebar__actions">
      <button type="submit" className="is-primary" disabled={!allowed} aria-busy={busy}>{t("connections.save")}</button>
    </div>
  </form>;
}

export function S3MountedRootForm({
  connectionId, mount, documentRevision, disabled, busy, submit,
}: FormControls & { connectionId: string; mount?: MountedRootProjection }) {
  const { t } = useI18n();
  const previous = mount?.root.protocol === "s3" ? mount.root.config : undefined;
  const [revision] = useState(documentRevision);
  const [name, setName] = useState(mount?.displayName ?? "");
  const [bucket, setBucket] = useState(previous?.bucket ?? "");
  const [prefix, setPrefix] = useState(previous?.prefix ?? "");
  const [fixed, setFixed] = useState(previous?.regionBinding.kind === "fixed");
  const [region, setRegion] = useState(previous?.regionBinding.kind === "fixed" ? previous.regionBinding.region : "us-east-1");
  const stale = revision !== documentRevision;
  const allowed = !disabled && !stale && validName(name) && /^[A-Za-z0-9._-]{1,255}$/.test(bucket)
    && bucket !== "." && bucket !== ".." && utf8ByteLength(prefix) <= 1024 && (!fixed || REGION.test(region));

  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!allowed) return;
    const regionBinding: RegionBinding = fixed ? { kind: "fixed", region } : { kind: "connectionDefault" };
    const root: S3MountedRootV1 = { bucket, prefix, regionBinding };
    submit(revision, mount ? { kind: "updateS3MountedRoot", mountId: mount.mountId, displayName: name, root }
      : { kind: "createS3MountedRoot", connectionId, displayName: name, root });
  }

  return <form className="connections-sidebar__route connections-sidebar__form" onSubmit={save}>
    <label>{t("connections.mountName")}<input value={name} onChange={(event) => setName(event.target.value)}
      maxLength={256} disabled={disabled} required /></label>
    <label>{t("connections.bucket")}<input value={bucket} onChange={(event) => setBucket(event.target.value)}
      maxLength={255} spellCheck={false} disabled={disabled} required /></label>
    <label>{t("connections.prefix")}<input value={prefix} onChange={(event) => setPrefix(event.target.value)}
      maxLength={1024} spellCheck={false} disabled={disabled} /></label>
    <label>{t("connections.regionBinding")}<select value={fixed ? "fixed" : "connectionDefault"} disabled={disabled}
      onChange={(event) => setFixed(event.target.value === "fixed")}>
      <option value="connectionDefault">{t("connections.connectionDefault")}</option>
      <option value="fixed">{t("connections.fixedRegion")}</option>
    </select></label>
    {fixed && <label>{t("connections.region")}<input value={region} onChange={(event) => setRegion(event.target.value)}
      maxLength={128} spellCheck={false} disabled={disabled} required /></label>}
    {stale && <p role="alert" className="connections-sidebar__notice is-warning">{t("connections.staleSettingsDocument")}</p>}
    <div className="connections-sidebar__actions">
      <button type="submit" className="is-primary" disabled={!allowed} aria-busy={busy}>{t("connections.saveMount")}</button>
    </div>
  </form>;
}

function validName(value: string): boolean {
  return value !== "" && value.trim() === value && utf8ByteLength(value) <= 256;
}

function validOrigin(value: string, transport: S3ConnectionAccess["transport"]): boolean {
  try {
    const url = new URL(value);
    return value.trim() === value && utf8ByteLength(value) <= 2048 && url.hostname !== ""
      && url.protocol === (transport === "httpCleartext" ? "http:" : "https:")
      && url.pathname === "/" && url.search === "" && url.hash === "" && url.username === "" && url.password === "";
  } catch {
    return false;
  }
}
