import { useEffect, useRef, useState, type FormEvent, type RefObject } from "react";
import type { HdfsConnectionSettingsV1, MountedRootProjection } from "../../generated/wire/types";
import type { HdfsConnectionFormDraft, HdfsMountFormDraft, HdfsEndpointFormRow, HdfsDataNodeFormRow, HdfsConnectionFormBasis, HdfsMountFormBasis } from "../../types";
import { useI18n } from "../../i18n";
import { Field, FormActions, RouteHeader } from "./ConnectionFormParts";

type Endpoint = HdfsConnectionSettingsV1["kdcEndpoints"][number];
type DataNode = HdfsConnectionSettingsV1["dataNodeMappings"][number];
const emptyEndpoint = (): Endpoint => ({ host: "", port: Number.NaN });
const emptyDataNode = (): DataNode => ({ advertisedEndpoint: emptyEndpoint(), connectEndpoint: emptyEndpoint(), servicePrincipal: "" });
const withinBytes = (value: string, limit: number) => value.length > 0 && new TextEncoder().encode(value).length <= limit;
const boundedEndpoint = (value: Endpoint) => withinBytes(value.host, 255) && Number.isInteger(value.port) && value.port >= 1 && value.port <= 65535;

/** Non-secret editing only. Submission requests the existing native transaction. */
export function HdfsConnectionForm({ mode, basis, displayName: initialName = "", config, busy, onCancel, onSubmit }: {
  mode: "create" | "edit";
  basis: HdfsConnectionFormBasis;
  displayName?: string;
  config?: HdfsConnectionSettingsV1;
  busy: boolean;
  onCancel(): void;
  onSubmit(draft: HdfsConnectionFormDraft): void;
}) {
  const { t, formats } = useI18n();
  // The draft and its OCC expectations are one opening snapshot. New props
  // invalidate that snapshot; they never authorize overwriting with old fields.
  const [opening] = useState<HdfsConnectionFormBasis>(() => ({ ...basis }));
  const stale = !sameConnectionBasis(opening, basis);
  const [displayName, setDisplayName] = useState(initialName);
  const [realm, setRealm] = useState(config?.realm ?? "");
  const [clientPrincipal, setClientPrincipal] = useState(config?.clientPrincipal ?? "");
  const [nameNode, setNameNode] = useState(config?.nameNode ?? { endpoint: emptyEndpoint(), servicePrincipal: "" });
  const [kdcs, setKdcs] = useState<HdfsEndpointFormRow[]>(() => (config?.kdcEndpoints ?? [emptyEndpoint()]).map((value, id) => ({ id, value })));
  const [dataNodes, setDataNodes] = useState<HdfsDataNodeFormRow[]>(() => (config?.dataNodeMappings ?? [emptyDataNode()]).map((value, id) => ({ id, value })));
  const formRef = useRef<HTMLFormElement>(null);
  const focusAfterRows = useRef<(() => void) | null>(null);
  useEffect(() => {
    focusAfterRows.current?.();
    focusAfterRows.current = null;
  }, [kdcs, dataNodes]);
  const nextKdc = useRef(kdcs.length);
  const nextDataNode = useRef(dataNodes.length);
  const kdcAdd = useRef<HTMLButtonElement>(null);
  const dataNodeAdd = useRef<HTMLButtonElement>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const failureRef = useRef<HTMLDivElement>(null);
  useEffect(() => { if (failure) failureRef.current?.focus(); }, [failure]);
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy || stale) return;
    const [firstKdc, ...otherKdcs] = kdcs;
    const [firstDataNode, ...otherDataNodes] = dataNodes;
    if (!firstKdc || kdcs.length > 8 || !firstDataNode || dataNodes.length > 64
      || (mode === "create" && !withinBytes(displayName, 256))
      || !withinBytes(realm, 255) || !withinBytes(clientPrincipal, 1024)
      || !boundedEndpoint(nameNode.endpoint) || !withinBytes(nameNode.servicePrincipal, 1024)
      || kdcs.some(({ value }) => !boundedEndpoint(value))
      || dataNodes.some(({ value }) => !boundedEndpoint(value.advertisedEndpoint)
        || !boundedEndpoint(value.connectEndpoint) || !withinBytes(value.servicePrincipal, 1024))) {
      setFailure(t("connections.hdfsBounds"));
      return;
    }
    setFailure(null);
    const config: HdfsConnectionSettingsV1 = {
      schemaVersion: 1, realm, clientPrincipal, nameNode,
      kdcEndpoints: [firstKdc.value, ...otherKdcs.map(({ value }) => value)],
      dataNodeMappings: [firstDataNode.value, ...otherDataNodes.map(({ value }) => value)],
      protection: "aes256Sha2GssapiPrivacyV1",
    };
    onSubmit({ protocol: "hdfs", mutation: opening.kind === "createHdfsConnection"
      ? { ...opening, displayName, config }
      : { ...opening, config } });
  };
  return (
    <form ref={formRef} className="connections-sidebar__form" onSubmit={submit}>
      <StaleDraftNotice stale={stale} />
      <fieldset className="connections-sidebar__hdfs-fields" disabled={busy || stale}>
        <legend className="visually-hidden">{t("connections.hdfsConfiguration")}</legend>
        {mode === "create" && <Field label={t("connections.name")}>
          <input required maxLength={256} value={displayName} onChange={(event) => setDisplayName(event.target.value)} />
        </Field>}
        <Field label={t("connections.hdfsRealm")}>
          <input required maxLength={255} autoCapitalize="none" spellCheck={false} value={realm} onChange={(event) => setRealm(event.target.value)} />
        </Field>
        <Field label={t("connections.hdfsClientPrincipal")}>
          <input required maxLength={1024} autoCapitalize="none" spellCheck={false} value={clientPrincipal} onChange={(event) => setClientPrincipal(event.target.value)} />
        </Field>
        <p className="connections-sidebar__empty-copy">{t("connections.hdfsExplicitIdentity")}</p>
        <fieldset className="connections-sidebar__hdfs-group">
          <legend>{t("connections.hdfsKdcEndpoints", { count: formats.number(kdcs.length) })}</legend>
          {kdcs.map((row, index) => <fieldset className="connections-sidebar__hdfs-row" key={row.id} data-hdfs-kdc={row.id}>
            <legend>{t("connections.hdfsKdcRow", { index: formats.number(index + 1) })}</legend>
            <EndpointFields endpoint={row.value} onChange={(value) => setKdcs((rows) => rows.map((item) => item.id === row.id ? { ...item, value } : item))} />
            <button type="button" disabled={kdcs.length === 1} onClick={() => {
              focusAfterRows.current = () => kdcAdd.current?.focus();
              setKdcs((rows) => rows.length > 1 ? rows.filter((item) => item.id !== row.id) : rows);
            }}>{t("connections.hdfsRemoveKdc", { index: formats.number(index + 1) })}</button>
          </fieldset>)}
          <button ref={kdcAdd} type="button" disabled={kdcs.length >= 8} onClick={() => {
            const id = nextKdc.current++;
            focusAfterRows.current = () => formRef.current?.querySelector<HTMLInputElement>(`[data-hdfs-kdc="${id}"] input`)?.focus();
            setKdcs((rows) => rows.length < 8 ? [...rows, { id, value: emptyEndpoint() }] : rows);
          }}>{t("connections.hdfsAddKdc")}</button>
        </fieldset>
        <fieldset className="connections-sidebar__hdfs-group">
          <legend>{t("connections.hdfsNameNode")}</legend>
          <EndpointFields endpoint={nameNode.endpoint} onChange={(endpoint) => setNameNode((value) => ({ ...value, endpoint }))} />
          <PrincipalField value={nameNode.servicePrincipal} onChange={(servicePrincipal) => setNameNode((value) => ({ ...value, servicePrincipal }))} />
        </fieldset>
        <fieldset className="connections-sidebar__hdfs-group">
          <legend>{t("connections.hdfsDataNodeMappings", { count: formats.number(dataNodes.length) })}</legend>
          {dataNodes.map((row, index) => <DataNodeFields key={row.id} rowId={row.id} value={row.value} index={index}
            canRemove={dataNodes.length > 1} onChange={(value) => setDataNodes((rows) => rows.map((item) => item.id === row.id ? { ...item, value } : item))}
            onRemove={() => {
              focusAfterRows.current = () => dataNodeAdd.current?.focus();
              setDataNodes((rows) => rows.length > 1 ? rows.filter((item) => item.id !== row.id) : rows);
            }} />)}
          <button ref={dataNodeAdd} type="button" disabled={dataNodes.length >= 64} onClick={() => {
            const id = nextDataNode.current++;
            focusAfterRows.current = () => formRef.current?.querySelector<HTMLInputElement>(`[data-hdfs-datanode="${id}"] input`)?.focus();
            setDataNodes((rows) => rows.length < 64 ? [...rows, { id, value: emptyDataNode() }] : rows);
          }}>{t("connections.hdfsAddDataNode")}</button>
        </fieldset>
      </fieldset>
      <div className="connections-sidebar__notice">
        <strong>{t("connections.hdfsProtectionTitle")}</strong>
        <span>{t("connections.hdfsProtectionMessage")}</span>
      </div>
      <div className="connections-sidebar__notice" data-credential-source="hdfsNativeKeytab">
        <strong>{t("connections.hdfsNativeKeytabTitle")}</strong>
        <span>{t(mode === "edit" ? "connections.hdfsReplaceKeytabMessage" : "connections.hdfsNativeKeytabMessage")}</span>
      </div>
      <div className="connections-sidebar__notice"><span>{t("connections.hdfs.savedMessage")}</span></div>
      <FormFailure message={failure} focusRef={failureRef} />
      <FormActions busy={busy} submitDisabled={stale} onCancel={onCancel} submitLabel={t("connections.hdfsImportAndSave")} />
    </form>
  );
}

function EndpointFields({ endpoint, onChange }: { endpoint: Endpoint; onChange(value: Endpoint): void }) {
  const { t } = useI18n();
  return <div className="connections-sidebar__hdfs-endpoint">
    <Field label={t("connections.hdfsHost")}><input required maxLength={255} autoCapitalize="none" spellCheck={false}
      value={endpoint.host} onChange={(event) => onChange({ ...endpoint, host: event.target.value })} /></Field>
    <Field label={t("connections.hdfsPort")}><input required type="number" min={1} max={65535} step={1}
      value={Number.isNaN(endpoint.port) ? "" : endpoint.port} onChange={(event) => onChange({ ...endpoint, port: event.target.valueAsNumber })} /></Field>
  </div>;
}
function PrincipalField({ value, onChange }: { value: string; onChange(value: string): void }) {
  const { t } = useI18n();
  return <Field label={t("connections.hdfsServicePrincipal")}><input required maxLength={1024} autoCapitalize="none" spellCheck={false}
    value={value} onChange={(event) => onChange(event.target.value)} /></Field>;
}
function DataNodeFields({ rowId, value, index, canRemove, onChange, onRemove }: {
  rowId: number; value: DataNode; index: number; canRemove: boolean; onChange(value: DataNode): void; onRemove(): void;
}) {
  const { t, formats } = useI18n();
  return <fieldset className="connections-sidebar__hdfs-row" data-hdfs-datanode={rowId}>
    <legend>{t("connections.hdfsDataNodeRow", { index: formats.number(index + 1) })}</legend>
    <fieldset className="connections-sidebar__hdfs-endpoint-group"><legend>{t("connections.hdfsAdvertisedEndpoint")}</legend>
      <EndpointFields endpoint={value.advertisedEndpoint} onChange={(advertisedEndpoint) => onChange({ ...value, advertisedEndpoint })} />
    </fieldset>
    <fieldset className="connections-sidebar__hdfs-endpoint-group"><legend>{t("connections.hdfsConnectEndpoint")}</legend>
      <EndpointFields endpoint={value.connectEndpoint} onChange={(connectEndpoint) => onChange({ ...value, connectEndpoint })} />
    </fieldset>
    <PrincipalField value={value.servicePrincipal} onChange={(servicePrincipal) => onChange({ ...value, servicePrincipal })} />
    <button type="button" disabled={!canRemove} onClick={onRemove}>{t("connections.hdfsRemoveDataNode", { index: formats.number(index + 1) })}</button>
  </fieldset>;
}
function FormFailure({ message, focusRef }: { message: string | null; focusRef: RefObject<HTMLDivElement | null> }) {
  return message ? <div ref={focusRef} role="alert" tabIndex={-1} className="connections-sidebar__notice is-error">{message}</div> : null;
}

export function HdfsMountForm({ basis, mountedRoot, busy, onCancel, onSubmit }: {
  basis: HdfsMountFormBasis;
  mountedRoot?: MountedRootProjection;
  busy: boolean;
  onCancel(): void;
  onSubmit(draft: HdfsMountFormDraft, mountId?: string): void;
}) {
  const { t } = useI18n();
  const [opening] = useState<HdfsMountFormBasis>(() => ({ ...basis }));
  const stale = opening.expectedDocumentRevision !== basis.expectedDocumentRevision
    || opening.connectionId !== basis.connectionId
    || opening.expectedConnectionRevision !== basis.expectedConnectionRevision
    || opening.mountId !== basis.mountId;
  const [displayName, setDisplayName] = useState(mountedRoot?.displayName ?? "");
  const [absolutePath, setAbsolutePath] = useState(mountedRoot?.root.protocol === "hdfs" ? mountedRoot.root.config.absolutePath : "/");
  const [failure, setFailure] = useState<string | null>(null);
  const failureRef = useRef<HTMLDivElement>(null);
  useEffect(() => { if (failure) failureRef.current?.focus(); }, [failure]);
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy || stale) return;
    if (!withinBytes(displayName, 256) || !withinBytes(absolutePath, 4096)) { setFailure(t("connections.hdfsBounds")); return; }
    setFailure(null);
    const mutation: HdfsMountFormDraft["mutation"] = opening.mountId === undefined
      ? { kind: "createHdfsMountedRoot", expectedDocumentRevision: opening.expectedDocumentRevision,
          connectionId: opening.connectionId, displayName, root: { absolutePath } }
      : { kind: "updateHdfsMountedRoot", expectedDocumentRevision: opening.expectedDocumentRevision,
          mountId: opening.mountId, displayName, root: { absolutePath } };
    onSubmit({ protocol: "hdfs", mutation }, opening.mountId);
  };
  return <form className="connections-sidebar__form" onSubmit={submit}>
    <RouteHeader title={mountedRoot ? t("connections.editMount") : t("connections.addMount")} onBack={onCancel} />
    <StaleDraftNotice stale={stale} />
    <fieldset className="connections-sidebar__hdfs-fields" disabled={busy || stale}>
      <legend className="visually-hidden">{t("connections.hdfsMountedPath")}</legend>
      <Field label={t("connections.mountName")}><input required maxLength={256} value={displayName} onChange={(event) => setDisplayName(event.target.value)} /></Field>
      <Field label={t("connections.hdfsAbsolutePath")}><input required maxLength={4096} autoCapitalize="none" spellCheck={false} value={absolutePath} onChange={(event) => setAbsolutePath(event.target.value)} /></Field>
      <p className="connections-sidebar__empty-copy">{t("connections.hdfsLiteralPath")}</p>
    </fieldset>
    <div className="connections-sidebar__notice"><span>{t("connections.hdfs.savedMessage")}</span></div>
    <FormFailure message={failure} focusRef={failureRef} />
    <FormActions busy={busy} submitDisabled={stale} onCancel={onCancel} submitLabel={t("connections.save")} />
  </form>;
}

function sameConnectionBasis(opening: HdfsConnectionFormBasis, current: HdfsConnectionFormBasis): boolean {
  if (opening.expectedDocumentRevision !== current.expectedDocumentRevision) return false;
  if (opening.kind === "createHdfsConnection") {
    return current.kind === "createHdfsConnection" && opening.presentationOrder === current.presentationOrder;
  }
  return current.kind === "replaceHdfsConnectionAccess"
    && opening.connectionId === current.connectionId
    && opening.expectedConnectionRevision === current.expectedConnectionRevision;
}

function StaleDraftNotice({ stale }: { stale: boolean }) {
  const { t } = useI18n();
  const notice = useRef<HTMLDivElement>(null);
  useEffect(() => { if (stale) notice.current?.focus(); }, [stale]);
  return stale ? <div ref={notice} role="alert" tabIndex={-1} className="connections-sidebar__notice is-warning">
    {t("connections.hdfsDraftStale")}
  </div> : null;
}
