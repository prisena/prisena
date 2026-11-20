import { useId, useRef, useState, type FormEvent } from "react";
import { utf8ByteLength } from "../../api/wire";
import type { ConnectionMutation, ConnectionProjection, HdfsConnectionSettingsV2, MountedRootProjection } from "../../generated/wire/types";
import { useI18n, type MessageKey } from "../../i18n";

type Endpoint = HdfsConnectionSettingsV2["nameNodes"][number]["endpoint"];
type MinimumProtection = NonNullable<HdfsConnectionSettingsV2["minimumProtection"]>;
type AddressMode = NonNullable<HdfsConnectionSettingsV2["dataNodeAddressMode"]>;
type EndpointDraft = { host: string; port: string };
type EndpointRow = { id: number; endpoint: EndpointDraft };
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
  const [revision] = useState(documentRevision);
  const [name, setName] = useState(connection?.displayName ?? "");
  const [user, setUser] = useState(current?.authentication.kind === "simple" ? current.authentication.userName : "");
  const [node, setNode] = useState(() => draftEndpoint(current?.nameNodes[0]?.endpoint ?? legacy?.nameNode.endpoint));
  const [protection, setProtection] = useState<MinimumProtection>(current?.minimumProtection ?? "followCluster");
  const [mode, setMode] = useState<AddressMode>(current?.dataNodeAddressMode ?? "ip");
  const [allowlist, setAllowlist] = useState<EndpointRow[]>(() => (current?.dataNodeAllowlist ?? []).map((endpoint, id) => ({ id, endpoint: draftEndpoint(endpoint) })));
  const [mappings, setMappings] = useState<MappingRow[]>(() => (current?.dataNodeMappings ?? []).map((mapping, id) => ({
    id,
    advertised: draftEndpoint(mapping.advertisedEndpoint),
    connect: draftEndpoint(mapping.connectEndpoint),
  })));
  const nextRowId = useRef(64);

  const stale = revision !== documentRevision;
  const endpoint = readEndpoint(node);
  const allowed = allowlist.map((row) => readEndpoint(row.endpoint)).filter(isPresent);
  const [firstAllowed, ...otherAllowed] = allowed;
  const wireAllowlist: HdfsConnectionSettingsV2["dataNodeAllowlist"] = firstAllowed
    ? [firstAllowed, ...otherAllowed] : undefined;
  const overrides = mappings.map((row) => {
    const advertisedEndpoint = readEndpoint(row.advertised);
    const connectEndpoint = readEndpoint(row.connect);
    return advertisedEndpoint && connectEndpoint ? { advertisedEndpoint, connectEndpoint } : null;
  });
  const config: HdfsConnectionSettingsV2 | null = endpoint && fits(user, 255)
    && allowed.length === allowlist.length && overrides.every(isPresent) ? {
      schemaVersion: 2,
      authentication: { kind: "simple", userName: user },
      nameNodes: [{ endpoint }],
      minimumProtection: protection,
      dataNodeAddressMode: mode,
      ...(wireAllowlist ? { dataNodeAllowlist: wireAllowlist } : {}),
      ...(overrides.length > 0 ? { dataNodeMappings: overrides } : {}),
    } : null;
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (disabled || stale || !config || !validDisplayName(name)) return;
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
    <fieldset className="connections-sidebar__hdfs-fields" disabled={busy}>
      <TextField label="connections.name" value={name} onChange={setName}
        problem={validDisplayName(name) ? undefined : "connections.invalidSavedName"} />
      <TextField label="connections.hdfsUserName" value={user} onChange={setUser}
        problem={fits(user, 255) ? undefined : "connections.invalidHdfsUser"} />
      <fieldset className="connections-sidebar__hdfs-group">
        <legend>{t("connections.hdfsNameNode")}</legend>
        <EndpointFields value={node} onChange={setNode} />
      </fieldset>
      <details className="connections-sidebar__technical">
        <summary>{t("connections.hdfsAdvanced")}</summary>
        <div className="connections-sidebar__hdfs-fields">
          <SelectField<MinimumProtection> label="connections.hdfsMinimumProtection" value={protection} options={PROTECTION} onChange={setProtection} />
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
    {(!connection || legacy) && <p className="connections-sidebar__empty-copy">{t("connections.hdfsV2SettingsVersion")}</p>}
    <FormSubmit disabled={disabled || !config || !validDisplayName(name)} stale={stale} busy={busy} label="connections.save" />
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
