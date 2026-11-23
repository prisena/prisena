import { useId, useRef, useState, type FormEvent } from "react";
import { pickHdfsConfiguration } from "../../api/connections";
import { utf8ByteLength } from "../../api/wire";
import type { ConnectionMutation, ConnectionProjection, HadoopProtection, HdfsConfigurationDraft, HdfsConnectionSettingsV2, MountedRootProjection } from "../../generated/wire/types";
import { useI18n, type MessageKey } from "../../i18n";

type Endpoint = HdfsConnectionSettingsV2["nameNodes"][number]["endpoint"];
type Authentication = HdfsConnectionSettingsV2["authentication"];
type KerberosAuthentication = Extract<Authentication, { kind: "kerberos" }>;
type MinimumProtection = NonNullable<HdfsConnectionSettingsV2["minimumProtection"]>;
type AddressMode = NonNullable<HdfsConnectionSettingsV2["dataNodeAddressMode"]>;
type EndpointDraft = { host: string; port: string };
type EndpointRow = { id: number; endpoint: EndpointDraft };
type NameNodeRow = EndpointRow & { servicePrincipal: string };
type MappingRow = { id: number; advertised: EndpointDraft; connect: EndpointDraft };

const PROTECTION: readonly Option<MinimumProtection>[] = [
  { value: "followCluster", label: "connections.hdfsFollowCluster" },
  { value: "integrityRequired", label: "connections.hdfsIntegrityRequired" },
  { value: "privacyRequired", label: "connections.hdfsPrivacyRequired" },
];
const ADDRESS_MODE: readonly Option<AddressMode>[] = [
  { value: "ip", label: "connections.hdfsAddressIp" },
  { value: "hostname", label: "connections.hdfsAddressHostname" },
];
const AUTHENTICATION: readonly Option<Authentication["kind"]>[] = [
  { value: "simple", label: "connections.hdfsSimpleAuthentication" },
  { value: "kerberos", label: "connections.hdfs.check.kerberos" },
];
const HADOOP_PROTECTION: Record<HadoopProtection, MessageKey> = {
  authentication: "connections.hdfs.check.authenticationOnly",
  integrity: "connections.hdfs.check.integrity",
  privacy: "connections.hdfs.check.privacy",
};

interface FormControls {
  documentRevision: number;
  disabled: boolean;
  busy: boolean;
  submit(revision: number, mutation: ConnectionMutation): void;
}

export function HdfsConnectionForm({ connection, documentRevision, disabled, busy, submit }: FormControls & {
  connection?: ConnectionProjection;
}) {
  const { t, formats } = useI18n();
  const previous = connection?.access.protocol === "hdfs" ? connection.access.config : undefined;
  const current = previous && "nameNodes" in previous ? previous : undefined;
  const legacy = previous && "nameNode" in previous ? previous : undefined;
  const savedKerberos = current?.authentication.kind === "kerberos" ? current.authentication : undefined;
  const [revision] = useState(documentRevision);
  const [name, setName] = useState(connection?.displayName ?? "");
  const [authentication, setAuthentication] = useState<Authentication["kind"]>(savedKerberos ? "kerberos" : "simple");
  const [user, setUser] = useState(current?.authentication.kind === "simple" ? current.authentication.userName : "");
  const [realm, setRealm] = useState(savedKerberos?.realm ?? legacy?.realm ?? "");
  const [client, setClient] = useState(savedKerberos?.clientPrincipal ?? legacy?.clientPrincipal ?? "");
  const [kdcs, setKdcs] = useState<EndpointRow[]>(() => {
    const saved = savedKerberos?.kdcEndpoints ?? legacy?.kdcEndpoints;
    return saved?.map((endpoint, id) => ({ id, endpoint: draftEndpoint(endpoint) }))
      ?? [{ id: 0, endpoint: { host: "", port: "88" } }];
  });
  const [nodes, setNodes] = useState<NameNodeRow[]>(() => {
    const saved = current?.nameNodes ?? (legacy ? [legacy.nameNode] : []);
    return saved.length > 0 ? saved.map((node, id) => ({
      id, endpoint: draftEndpoint(node.endpoint), servicePrincipal: node.servicePrincipal ?? "",
    })) : [{ id: 0, endpoint: draftEndpoint(), servicePrincipal: "" }];
  });
  const [protection, setProtection] = useState<MinimumProtection>(current?.minimumProtection ?? "followCluster");
  const [mode, setMode] = useState<AddressMode>(current?.dataNodeAddressMode ?? "ip");
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [importing, setImporting] = useState(false);
  const [imported, setImported] = useState<HdfsConfigurationDraft | null>(null);
  const [importFailure, setImportFailure] = useState<MessageKey | null>(null);
  const [allowlist, setAllowlist] = useState<EndpointRow[]>(() => (current?.dataNodeAllowlist ?? []).map((endpoint, id) => ({ id, endpoint: draftEndpoint(endpoint) })));
  const [mappings, setMappings] = useState<MappingRow[]>(() => (current?.dataNodeMappings ?? []).map((mapping, id) => ({
    id,
    advertised: draftEndpoint(mapping.advertisedEndpoint),
    connect: draftEndpoint(mapping.connectEndpoint),
  })));
  const nextRowId = useRef(64);
  const addKdc = useRef<HTMLButtonElement>(null);
  const addNameNode = useRef<HTMLButtonElement>(null);
  const describeProtection = (choices: readonly HadoopProtection[] | undefined) =>
    choices ? choices.map((choice) => t(HADOOP_PROTECTION[choice])).join(", ") : t("connections.hdfsXmlUnspecified");

  const stale = revision !== documentRevision;
  const kerberos = authentication === "kerberos";
  const realmValid = /^[\x20-\x7e]{1,255}$/.test(realm);
  const clientValid = fits(client, 1024);
  const endpoints = kdcs.map((row) => readEndpoint(row.endpoint)).filter(isPresent);
  const [firstKdc, ...otherKdcs] = endpoints;
  const kdcEndpoints: KerberosAuthentication["kdcEndpoints"] | null = firstKdc && endpoints.length === kdcs.length
    ? [firstKdc, ...otherKdcs] : null;
  const auth: Authentication | null = kerberos
    ? (realmValid && clientValid && kdcEndpoints ? { kind: "kerberos", realm, clientPrincipal: client, kdcEndpoints } : null)
    : (fits(user, 255) ? { kind: "simple", userName: user } : null);
  const nameNodes = nodes.map((row) => {
    const endpoint = readEndpoint(row.endpoint);
    return endpoint && (!kerberos || fits(row.servicePrincipal, 1024))
      ? { endpoint, ...(kerberos ? { servicePrincipal: row.servicePrincipal } : {}) }
      : null;
  }).filter(isPresent);
  const [firstNode, ...otherNodes] = nameNodes;
  const allowed = allowlist.map((row) => readEndpoint(row.endpoint)).filter(isPresent);
  const [firstAllowed, ...otherAllowed] = allowed;
  const wireAllowlist: HdfsConnectionSettingsV2["dataNodeAllowlist"] = firstAllowed
    ? [firstAllowed, ...otherAllowed] : undefined;
  const overrides = mappings.map((row) => {
    const advertisedEndpoint = readEndpoint(row.advertised);
    const connectEndpoint = readEndpoint(row.connect);
    return advertisedEndpoint && connectEndpoint ? { advertisedEndpoint, connectEndpoint } : null;
  });
  const config: HdfsConnectionSettingsV2 | null = firstNode && nameNodes.length === nodes.length && auth
    && allowed.length === allowlist.length && overrides.every(isPresent) ? {
      schemaVersion: 2,
      authentication: auth,
      nameNodes: [firstNode, ...otherNodes],
      minimumProtection: protection,
      dataNodeAddressMode: mode,
      ...(wireAllowlist ? { dataNodeAllowlist: wireAllowlist } : {}),
      ...(overrides.length > 0 ? { dataNodeMappings: overrides } : {}),
    } : null;
  async function importConfiguration() {
    if (connection || disabled || stale || importing) return;
    setImporting(true);
    setImportFailure(null);
    try {
      const result = await pickHdfsConfiguration();
      if (result.kind === "rejected") {
        setImportFailure(`connections.hdfsXml.${result.reason}`);
      } else if (result.kind === "draft") {
        const { draft } = result;
        setImported(draft);
        setName(draft.nameservice);
        setAuthentication(draft.authentication.kind);
        if (draft.authentication.kind === "kerberos") setRealm(draft.authentication.realm);
        setNodes(draft.nameNodes.map((node) => ({
          id: nextRowId.current++, endpoint: draftEndpoint(node.endpoint), servicePrincipal: node.servicePrincipal ?? "",
        })));
        setProtection(draft.minimumProtection);
        setMode(draft.dataNodeAddressMode);
        setAdvancedOpen(true);
      }
    } catch {
      setImportFailure("connections.hdfsXml.pickerUnavailable");
    } finally {
      setImporting(false);
    }
  }
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (disabled || stale || importing || !config || !validDisplayName(name)) return;
    submit(revision, connection ? {
      kind: "updateHdfsConnection",
      connectionId: connection.connectionId,
      expectedConnectionRevision: connection.connectionRevision,
      displayName: name,
      config,
    } : { kind: "createHdfsConnection", displayName: name, config });
  }

  return <form className="connections-sidebar__form" onSubmit={save}>
    {legacy && <p className="connections-sidebar__empty-copy">{t("connections.hdfsUpdateMessage")}</p>}
    {!connection && <div className="connections-sidebar__actions">
      <button type="button" disabled={disabled || stale || importing} onClick={() => void importConfiguration()}>
        {t(importing ? "connections.hdfsXmlPicking" : "connections.hdfsXmlImport")}
      </button>
    </div>}
    {importFailure && <p role="alert" className="connections-sidebar__notice is-error">{t(importFailure)}</p>}
    {imported && <p role="status" className="connections-sidebar__notice">
      {t("connections.hdfsXmlDraft", { nameservice: imported.nameservice })}
    </p>}
    <fieldset className="connections-sidebar__hdfs-fields" disabled={busy || importing}>
      <TextField label="connections.name" value={name} onChange={setName}
        problem={validDisplayName(name) ? undefined : "connections.invalidSavedName"} />
      {!savedKerberos && <SelectField<Authentication["kind"]> label="connections.hdfsAuthentication"
        value={authentication} options={AUTHENTICATION} onChange={setAuthentication} />}
      {kerberos ? <fieldset className="connections-sidebar__hdfs-group">
        <legend>{t("connections.hdfs.check.kerberos")}</legend>
        <TextField label="connections.hdfsRealm" value={realm} onChange={setRealm}
          problem={realmValid ? undefined : "connections.invalidHdfsRealm"} />
        <TextField label="connections.hdfsClientPrincipal" value={client} onChange={setClient}
          problem={clientValid ? undefined : "connections.invalidHdfsPrincipal"} />
        <fieldset className="connections-sidebar__hdfs-group">
          <legend>{t("connections.hdfsKdcEndpoints", { count: formats.number(kdcs.length) })}</legend>
          {kdcs.map((row, index) => {
            const number = { index: formats.number(index + 1) };
            return <fieldset key={row.id} className="connections-sidebar__hdfs-row">
              <legend>{t("connections.hdfsKdcRow", number)}</legend>
              <EndpointFields value={row.endpoint} onChange={(endpoint) => setKdcs((rows) => rows.map((item) => item.id === row.id ? { ...item, endpoint } : item))} />
              {kdcs.length > 1 && <button type="button" onClick={() => {
                setKdcs((rows) => rows.filter((item) => item.id !== row.id));
                requestAnimationFrame(() => addKdc.current?.focus());
              }}>{t("connections.hdfsRemoveKdc", number)}</button>}
            </fieldset>;
          })}
          <button type="button" ref={addKdc} disabled={kdcs.length >= 8} onClick={() => {
            const id = nextRowId.current++;
            setKdcs((rows) => [...rows, { id, endpoint: { host: "", port: "88" } }]);
          }}>{t("connections.hdfsAddKdc")}</button>
        </fieldset>
      </fieldset> : <TextField label="connections.hdfsUserName" value={user} onChange={setUser}
        problem={fits(user, 255) ? undefined : "connections.invalidHdfsUser"} />}
      <fieldset className="connections-sidebar__hdfs-group">
        <legend>{t("connections.hdfsNameNodes", { count: formats.number(nodes.length) })}</legend>
        {nodes.map((row, index) => {
          const number = { index: formats.number(index + 1) };
          return <fieldset key={row.id} className="connections-sidebar__hdfs-row">
            <legend>{t("connections.hdfsNameNodeRow", number)}</legend>
            <EndpointFields value={row.endpoint}
              onChange={(endpoint) => setNodes((rows) => rows.map((item) => item.id === row.id ? { ...item, endpoint } : item))} />
            {kerberos && <TextField label="connections.hdfsServicePrincipal" value={row.servicePrincipal}
              onChange={(servicePrincipal) => setNodes((rows) => rows.map((item) => item.id === row.id ? { ...item, servicePrincipal } : item))}
              problem={fits(row.servicePrincipal, 1024) ? undefined : "connections.invalidHdfsPrincipal"} />}
            {nodes.length > 1 && <button type="button" onClick={() => {
              setNodes((rows) => rows.filter((item) => item.id !== row.id));
              requestAnimationFrame(() => addNameNode.current?.focus());
            }}>{t("connections.hdfsRemoveNameNode", number)}</button>}
          </fieldset>;
        })}
        <button type="button" ref={addNameNode} disabled={nodes.length >= 8} onClick={() => {
          const id = nextRowId.current++;
          setNodes((rows) => [...rows, { id, endpoint: draftEndpoint(), servicePrincipal: "" }]);
        }}>{t("connections.hdfsAddNameNode")}</button>
      </fieldset>
      <details className="connections-sidebar__technical" open={advancedOpen}
        onToggle={(event) => setAdvancedOpen(event.currentTarget.open)}>
        <summary>{t("connections.hdfsAdvanced")}</summary>
        <div className="connections-sidebar__hdfs-fields">
          <SelectField<MinimumProtection> label="connections.hdfsMinimumProtection" value={protection} options={PROTECTION} onChange={setProtection} />
          {(imported?.nameNodeProtection || imported?.dataNodeProtection) && <p className="connections-sidebar__empty-copy">
            {t("connections.hdfsXmlLinkProtection", {
              nameNode: describeProtection(imported.nameNodeProtection),
              dataNode: describeProtection(imported.dataNodeProtection),
            })}
          </p>}
          <SelectField<AddressMode> label="connections.hdfsAddressMode" value={mode} options={ADDRESS_MODE} onChange={setMode} />
          <fieldset className="connections-sidebar__hdfs-group">
            <legend>{t("connections.hdfsAllowlist", { count: formats.number(allowlist.length) })}</legend>
            {allowlist.map((row, index) => {
              const number = { index: formats.number(index + 1) };
              return <fieldset key={row.id} className="connections-sidebar__hdfs-row">
                <legend>{t("connections.hdfsAllowlistRow", number)}</legend>
                <EndpointFields value={row.endpoint} onChange={(endpoint) => setAllowlist((rows) => rows.map((item) => item.id === row.id ? { ...item, endpoint } : item))} />
                <button type="button" onClick={() => setAllowlist((rows) => rows.filter((item) => item.id !== row.id))}>{t("connections.hdfsRemoveAllowedEndpoint", number)}</button>
              </fieldset>;
            })}
            <button type="button" disabled={allowlist.length >= 64} onClick={() => {
              const id = nextRowId.current++;
              setAllowlist((rows) => [...rows, { id, endpoint: draftEndpoint() }]);
            }}>{t("connections.hdfsAddAllowedEndpoint")}</button>
          </fieldset>
          <fieldset className="connections-sidebar__hdfs-group">
            <legend>{t("connections.hdfsDataNodeMappings", { count: formats.number(mappings.length) })}</legend>
            {mappings.map((row, index) => {
              const number = { index: formats.number(index + 1) };
              return <fieldset key={row.id} className="connections-sidebar__hdfs-row">
                <legend>{t("connections.hdfsDataNodeRow", number)}</legend>
                <fieldset className="connections-sidebar__hdfs-endpoint-group">
                  <legend>{t("connections.hdfsAdvertisedEndpoint")}</legend>
                  <EndpointFields value={row.advertised} onChange={(advertised) => setMappings((rows) => rows.map((item) => item.id === row.id ? { ...item, advertised } : item))} />
                </fieldset>
                <fieldset className="connections-sidebar__hdfs-endpoint-group">
                  <legend>{t("connections.hdfsConnectOverride")}</legend>
                  <EndpointFields value={row.connect} onChange={(connect) => setMappings((rows) => rows.map((item) => item.id === row.id ? { ...item, connect } : item))} />
                </fieldset>
                <button type="button" onClick={() => setMappings((rows) => rows.filter((item) => item.id !== row.id))}>{t("connections.hdfsRemoveDataNode", number)}</button>
              </fieldset>;
            })}
            <button type="button" disabled={mappings.length >= 64} onClick={() => {
              const id = nextRowId.current++;
              setMappings((rows) => [...rows, { id, advertised: draftEndpoint(), connect: draftEndpoint() }]);
            }}>{t("connections.hdfsAddDataNode")}</button>
          </fieldset>
        </div>
      </details>
    </fieldset>
    {kerberos && <p className="connections-sidebar__empty-copy">{t(savedKerberos ? "connections.hdfsReplaceKeytabMessage" : "connections.hdfsNativeKeytabMessage")}</p>}
    {(!connection || legacy) && <p className="connections-sidebar__empty-copy">{t("connections.hdfsV2SettingsVersion")}</p>}
    <FormSubmit disabled={disabled || importing || !config || !validDisplayName(name)} stale={stale} busy={busy}
      label={kerberos ? "connections.hdfsImportAndSave" : "connections.save"} />
  </form>;
}

export function HdfsMountedRootForm({ connectionId, mount, documentRevision, disabled, busy, submit }: FormControls & {
  connectionId: string;
  mount?: MountedRootProjection;
}) {
  const { t } = useI18n();
  const [revision] = useState(documentRevision);
  const [name, setName] = useState(mount?.displayName ?? "");
  const [path, setPath] = useState(mount?.root.protocol === "hdfs" ? mount.root.config.absolutePath : "/");
  const stale = revision !== documentRevision;
  const pathValid = path.startsWith("/") && fits(path, 4096);
  const valid = validDisplayName(name) && pathValid;
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (disabled || stale || !valid) return;
    const root = { absolutePath: path };
    submit(revision, mount ? { kind: "updateHdfsMountedRoot", mountId: mount.mountId, displayName: name, root }
      : { kind: "createHdfsMountedRoot", connectionId, displayName: name, root });
  }
  return <form className="connections-sidebar__form" onSubmit={save}>
    <fieldset className="connections-sidebar__hdfs-fields" disabled={busy}>
      <TextField label="connections.mountName" value={name} onChange={setName}
        problem={validDisplayName(name) ? undefined : "connections.invalidSavedName"} />
      <TextField label="connections.hdfsAbsolutePath" value={path} onChange={setPath}
        problem={pathValid ? undefined : "connections.invalidHdfsPath"} />
    </fieldset>
    <p className="connections-sidebar__empty-copy">{t("connections.hdfsLiteralPath")}</p>
    <FormSubmit disabled={disabled || !valid} stale={stale} busy={busy} label="connections.saveMount" />
  </form>;
}

function FormSubmit({ disabled, stale, busy, label }: { disabled: boolean; stale: boolean; busy: boolean; label: MessageKey }) {
  const { t } = useI18n();
  return <>
    {stale && <p role="alert" className="connections-sidebar__notice is-warning">{t("connections.hdfsDraftStale")}</p>}
    <div className="connections-sidebar__form-actions">
      <button type="submit" className="is-primary" disabled={disabled || stale || busy}>{t(busy ? "connections.saving" : label)}</button>
    </div>
  </>;
}

function TextField({ label, value, onChange, problem, numeric = false }: {
  label: MessageKey; value: string; onChange(value: string): void; problem?: MessageKey; numeric?: boolean;
}) {
  const { t } = useI18n();
  const fieldId = useId();
  const problemId = fieldId + "-problem";
  const showProblem = problem !== undefined && value.length > 0;
  return <div className="connections-sidebar__field">
    <label htmlFor={fieldId}>{t(label)}</label>
    <input id={fieldId} required inputMode={numeric ? "numeric" : undefined} autoComplete="off" spellCheck={false}
      aria-invalid={showProblem || undefined} aria-describedby={showProblem ? problemId : undefined}
      value={value} onChange={(event) => onChange(event.currentTarget.value)} />
    {showProblem && <span className="connections-sidebar__field-error" id={problemId}>{t(problem)}</span>}
  </div>;
}

interface Option<T> { value: T; label: MessageKey }

function SelectField<T extends string>({ label, value, options, onChange }: {
  label: MessageKey; value: T; options: readonly Option<T>[]; onChange(value: T): void;
}) {
  const { t } = useI18n();
  return <label className="connections-sidebar__field">{t(label)}
    <select value={value} onChange={(event) => onChange(options.find((option) => option.value === event.currentTarget.value)?.value ?? value)}>
      {options.map((option) => <option key={option.value} value={option.value}>{t(option.label)}</option>)}
    </select>
  </label>;
}

function EndpointFields({ value, onChange }: { value: EndpointDraft; onChange(value: EndpointDraft): void }) {
  return <div className="connections-sidebar__hdfs-endpoint">
    <TextField label="connections.hdfsHost" value={value.host} onChange={(host) => onChange({ ...value, host })}
      problem={validHost(value.host) ? undefined : "connections.invalidHdfsHost"} />
    <TextField label="connections.hdfsPort" value={value.port} numeric onChange={(port) => onChange({ ...value, port })}
      problem={readPort(value.port) === null ? "connections.invalidHdfsPort" : undefined} />
  </div>;
}

function draftEndpoint(endpoint?: Endpoint): EndpointDraft {
  return endpoint ? { host: endpoint.host, port: String(endpoint.port) } : { host: "", port: "" };
}

function readEndpoint(draft: EndpointDraft): Endpoint | null {
  const port = readPort(draft.port);
  return port !== null && validHost(draft.host) ? { host: draft.host, port } : null;
}

function readPort(value: string): number | null {
  const port = Number(value);
  return /^[0-9]{1,5}$/.test(value) && port >= 1 && port <= 65535 ? port : null;
}

function validHost(host: string): boolean {
  return fits(host, 255) && !/\s/u.test(host);
}

function isPresent<T>(value: T | null): value is T { return value !== null; }

function fits(value: string, bytes: number): boolean {
  return value.length > 0 && utf8ByteLength(value) <= bytes && !/[\u0000-\u001f\u007f-\u009f]/u.test(value);
}

function validDisplayName(value: string): boolean {
  return value === value.trim() && value.length > 0 && utf8ByteLength(value) <= 256 && !/[\u0000-\u001f\u007f]/u.test(value);
}
