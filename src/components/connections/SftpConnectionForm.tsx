import { useEffect, useRef, useState, type FormEvent, type RefObject } from "react";
import type {
  MountedRootProjection,
  SftpAuthenticationMethodV1,
  SftpConnectionSettingsV1,
} from "../../generated/wire/types";
import type {
  SftpConnectionFormBasis,
  SftpConnectionFormDraft,
  SftpMountFormBasis,
  SftpMountFormDraft,
} from "../../types";
import { useI18n } from "../../i18n";
import { Field, FormActions, RouteHeader } from "./ConnectionFormParts";
import { validMountDisplayName, validSheetDisplayName } from "./displayText";

const encoder = new TextEncoder();
const utf8Bytes = (value: string) => encoder.encode(value).length;

/**
 * The native admission rules (`sftp_settings.rs`), checked before the native
 * sheet opens so a typo is reported here. Native validation remains the
 * authority.
 *
 * A host is a DNS name of letters, digits, '.', '-' and '_', or an IPv6
 * literal without brackets or a zone: a ':' admits nothing else, so
 * `name:port` is refused (WP10b review).
 */
export function validSftpHost(host: string): boolean {
  if (host.length === 0 || host.length > 253) return false;
  if (host.includes(":")) return validIpv6Literal(host);
  return /^[A-Za-z0-9._-]+$/.test(host);
}

/**
 * An IPv6 literal as Rust's `Ipv6Addr::from_str` reads it: eight groups of
 * one to four hex digits, one `::` for a run of zero groups, and optionally
 * a dotted IPv4 address as the last two groups. No brackets, no zone id.
 */
export function validIpv6Literal(text: string): boolean {
  const halves = text.split("::");
  if (halves.length > 2) return false;
  const groups = halves.flatMap((half) => half === "" ? [] : half.split(":"));
  const last = groups.length - 1;
  // An IPv4 address ends the literal: the last group of a non-empty last half.
  const ipv4 = last >= 0 && halves[halves.length - 1] !== "" && groups[last].includes(".");
  let count = 0;
  for (const [index, group] of groups.entries()) {
    if (ipv4 && index === last) {
      if (!validIpv4Literal(group)) return false;
      count += 2;
    } else if (/^[0-9A-Fa-f]{1,4}$/.test(group)) {
      count += 1;
    } else {
      // Also an empty group: a stray single ':'.
      return false;
    }
  }
  return halves.length === 2 ? count <= 7 : count === 8;
}

function validIpv4Literal(text: string): boolean {
  const octets = text.split(".");
  return octets.length === 4 && octets.every((octet) => /^(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)$/.test(octet));
}

/** At most 128 ASCII letters, digits, '.', '_', '-', '@' and '\\', not starting with '-'. */
export function validSftpUsername(username: string): boolean {
  return username.length > 0 && username.length <= 128 && /^[A-Za-z0-9._@\\][A-Za-z0-9._@\\-]*$/.test(username);
}

/**
 * An SFTP Connection's name, shown in the native trust and credential
 * sheets: native's full rule (WP11b review F11) — 1–256 UTF-8 bytes, no
 * leading or trailing space, and no control, format, line/paragraph
 * separator, non-ordinary space or default-ignorable character, so it can
 * neither forge, pad nor hide a line.
 */
export function validSftpDisplayName(name: string): boolean {
  return validSheetDisplayName(name);
}
export function validSftpPort(port: number): boolean {
  return Number.isInteger(port) && port >= 1 && port <= 65535;
}
/** `/`, or `/` and non-empty components other than `.` and `..`; never normalized. */
export function validSftpAbsolutePath(path: string): boolean {
  if (!path.startsWith("/") || utf8Bytes(path) > 4096 || path.includes("\u0000")) return false;
  if (path === "/") return true;
  const components = path.slice(1).split("/");
  return components.length <= 256 && components.every((component) => component !== "" && component !== "." && component !== "..");
}

/**
 * Non-secret SFTP editing (WP10b; owner D6). Saving asks the native shell to
 * collect the password or OpenSSH private key in its own sheet; this form
 * has no credential, key path or fingerprint field, and nothing it holds is
 * a secret. Every access edit enters a new credential.
 */
export function SftpConnectionForm({ mode, basis, displayName: initialName = "", config, busy, onCancel, onSubmit }: {
  mode: "create" | "edit";
  basis: SftpConnectionFormBasis;
  displayName?: string;
  config?: SftpConnectionSettingsV1;
  busy: boolean;
  onCancel(): void;
  onSubmit(draft: SftpConnectionFormDraft): void;
}) {
  const { t } = useI18n();
  // The draft and its OCC expectations are one opening snapshot.
  const [opening] = useState<SftpConnectionFormBasis>(() => ({ ...basis }));
  const stale = !sameConnectionBasis(opening, basis);
  const [displayName, setDisplayName] = useState(initialName);
  const [host, setHost] = useState(config?.host ?? "");
  const [port, setPort] = useState(config?.port ?? 22);
  const [username, setUsername] = useState(config?.username ?? "");
  const [authentication, setAuthentication] = useState<SftpAuthenticationMethodV1>(config?.authentication ?? "openSshPrivateKey");
  const [failure, setFailure] = useState<string | null>(null);
  const failureRef = useRef<HTMLDivElement>(null);
  useEffect(() => { if (failure) failureRef.current?.focus(); }, [failure]);
  const endpointChanged = config !== undefined && (config.host !== host || config.port !== port);
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy || stale) return;
    if (mode === "create" && !validSftpDisplayName(displayName)) {
      setFailure(t("connections.form.nameRefused"));
      return;
    }
    if (!validSftpHost(host) || !validSftpPort(port) || !validSftpUsername(username)) {
      setFailure(t("connections.sftp.bounds"));
      return;
    }
    setFailure(null);
    const next: SftpConnectionSettingsV1 = { schemaVersion: 1, host, port, username, authentication };
    onSubmit({ protocol: "sftp", mutation: opening.kind === "createSftpConnection"
      ? { ...opening, displayName, config: next }
      : { ...opening, config: next } });
  };
  return (
    <form className="connections-sidebar__form" onSubmit={submit} data-connection-protocol="sftp">
      <StaleDraftNotice stale={stale} />
      <fieldset className="connections-sidebar__hdfs-fields" disabled={busy || stale}>
        <legend className="visually-hidden">{t("connections.sftp.configuration")}</legend>
        {mode === "create" && <Field label={t("connections.name")}>
          <input required maxLength={256} value={displayName} onChange={(event) => setDisplayName(event.target.value)} />
        </Field>}
        <div className="connections-sidebar__hdfs-endpoint">
          <Field label={t("connections.sftp.host")}>
            <input required maxLength={253} autoCapitalize="none" autoCorrect="off" spellCheck={false}
              value={host} onChange={(event) => setHost(event.target.value.trim())} />
          </Field>
          <Field label={t("connections.sftp.port")}>
            <input required type="number" min={1} max={65535} step={1}
              value={Number.isNaN(port) ? "" : port} onChange={(event) => setPort(event.target.valueAsNumber)} />
          </Field>
        </div>
        <p className="connections-sidebar__empty-copy">{t("connections.sftp.hostHelp")}</p>
        <Field label={t("connections.sftp.username")}>
          <input required maxLength={128} autoCapitalize="none" autoCorrect="off" spellCheck={false}
            value={username} onChange={(event) => setUsername(event.target.value)} />
        </Field>
        <fieldset className="connections-sidebar__hdfs-group" data-sftp-authentication={authentication}>
          <legend>{t("connections.sftp.authentication")}</legend>
          <label className="connections-sidebar__checkbox">
            <input type="radio" name="sftp-authentication" value="openSshPrivateKey"
              checked={authentication === "openSshPrivateKey"} onChange={() => setAuthentication("openSshPrivateKey")} />
            <span>{t("connections.sftp.methodPrivateKey")}</span>
          </label>
          <label className="connections-sidebar__checkbox">
            <input type="radio" name="sftp-authentication" value="password"
              checked={authentication === "password"} onChange={() => setAuthentication("password")} />
            <span>{t("connections.sftp.methodPassword")}</span>
          </label>
          <p className="connections-sidebar__empty-copy">{t(authentication === "password"
            ? "connections.sftp.methodPasswordHelp"
            : "connections.sftp.methodPrivateKeyHelp")}</p>
        </fieldset>
      </fieldset>
      <div className="connections-sidebar__notice" data-credential-source="sftpNativeSheet">
        <strong>{t("connections.sftp.nativeCredentialTitle")}</strong>
        <span>{t(mode === "edit" ? "connections.sftp.replaceCredentialMessage" : "connections.sftp.nativeCredentialMessage")}</span>
      </div>
      <div className="connections-sidebar__notice">
        <strong>{t("connections.sftp.hostKeyTitle")}</strong>
        <span>{t(endpointChanged ? "connections.sftp.hostKeyEndpointChanged" : "connections.sftp.hostKeyMessage")}</span>
      </div>
      <FormFailure message={failure} focusRef={failureRef} />
      <FormActions busy={busy} submitDisabled={stale} onCancel={onCancel}
        submitLabel={t(authentication === "password" ? "connections.sftp.enterPasswordAndSave" : "connections.sftp.chooseKeyAndSave")} />
    </form>
  );
}

/** One literal absolute server path; saving performs no remote check. */
export function SftpMountForm({ basis, mountedRoot, busy, onCancel, onSubmit }: {
  basis: SftpMountFormBasis;
  mountedRoot?: MountedRootProjection;
  busy: boolean;
  onCancel(): void;
  onSubmit(draft: SftpMountFormDraft, mountId?: string): void;
}) {
  const { t } = useI18n();
  const [opening] = useState<SftpMountFormBasis>(() => ({ ...basis }));
  const stale = opening.expectedDocumentRevision !== basis.expectedDocumentRevision
    || opening.connectionId !== basis.connectionId
    || opening.expectedConnectionRevision !== basis.expectedConnectionRevision
    || opening.mountId !== basis.mountId;
  const [displayName, setDisplayName] = useState(mountedRoot?.displayName ?? "");
  const [absolutePath, setAbsolutePath] = useState(mountedRoot?.root.protocol === "sftp" ? mountedRoot.root.config.absolutePath : "/");
  const [failure, setFailure] = useState<string | null>(null);
  const failureRef = useRef<HTMLDivElement>(null);
  useEffect(() => { if (failure) failureRef.current?.focus(); }, [failure]);
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy || stale) return;
    if (!validMountDisplayName(displayName)) {
      setFailure(t("connections.form.mountNameRefused"));
      return;
    }
    if (!validSftpAbsolutePath(absolutePath)) {
      setFailure(t("connections.sftp.pathBounds"));
      return;
    }
    setFailure(null);
    const mutation: SftpMountFormDraft["mutation"] = opening.mountId === undefined
      ? { kind: "createSftpMountedRoot", expectedDocumentRevision: opening.expectedDocumentRevision,
          connectionId: opening.connectionId, displayName, root: { absolutePath } }
      : { kind: "updateSftpMountedRoot", expectedDocumentRevision: opening.expectedDocumentRevision,
          mountId: opening.mountId, displayName, root: { absolutePath } };
    onSubmit({ protocol: "sftp", mutation }, opening.mountId);
  };
  return <form className="connections-sidebar__form" onSubmit={submit} data-connection-protocol="sftp">
    <RouteHeader title={mountedRoot ? t("connections.editMount") : t("connections.addMount")} onBack={onCancel} />
    <StaleDraftNotice stale={stale} />
    <fieldset className="connections-sidebar__hdfs-fields" disabled={busy || stale}>
      <legend className="visually-hidden">{t("connections.sftp.mountedPath")}</legend>
      <Field label={t("connections.mountName")}><input required maxLength={256} value={displayName} onChange={(event) => setDisplayName(event.target.value)} /></Field>
      <Field label={t("connections.sftp.absolutePath")}><input required maxLength={4096} autoCapitalize="none" autoCorrect="off" spellCheck={false} value={absolutePath} onChange={(event) => setAbsolutePath(event.target.value)} /></Field>
      <p className="connections-sidebar__empty-copy">{t("connections.sftp.literalPath")}</p>
    </fieldset>
    <FormFailure message={failure} focusRef={failureRef} />
    <FormActions busy={busy} submitDisabled={stale} onCancel={onCancel} submitLabel={t("connections.save")} />
  </form>;
}

function sameConnectionBasis(opening: SftpConnectionFormBasis, current: SftpConnectionFormBasis): boolean {
  if (opening.expectedDocumentRevision !== current.expectedDocumentRevision) return false;
  if (opening.kind === "createSftpConnection") {
    return current.kind === "createSftpConnection" && opening.presentationOrder === current.presentationOrder;
  }
  return current.kind === "replaceSftpConnectionAccess"
    && opening.connectionId === current.connectionId
    && opening.expectedConnectionRevision === current.expectedConnectionRevision;
}

function FormFailure({ message, focusRef }: { message: string | null; focusRef: RefObject<HTMLDivElement | null> }) {
  return message ? <div ref={focusRef} role="alert" tabIndex={-1} className="connections-sidebar__notice is-error">{message}</div> : null;
}

function StaleDraftNotice({ stale }: { stale: boolean }) {
  const { t } = useI18n();
  const notice = useRef<HTMLDivElement>(null);
  useEffect(() => { if (stale) notice.current?.focus(); }, [stale]);
  return stale ? <div ref={notice} role="alert" tabIndex={-1} className="connections-sidebar__notice is-warning">
    {t("connections.hdfsDraftStale")}
  </div> : null;
}
