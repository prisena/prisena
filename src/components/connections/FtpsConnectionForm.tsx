import { useEffect, useRef, useState, type FormEvent, type RefObject } from "react";
import type {
  FtpsConnectionSettingsV1,
  FtpsModeV1,
  MountedRootProjection,
} from "../../generated/wire/types";
import type {
  FtpsConnectionFormBasis,
  FtpsConnectionFormDraft,
  FtpsMountFormBasis,
  FtpsMountFormDraft,
} from "../../types";
import { useI18n } from "../../i18n";
import { Field, FormActions, RouteHeader } from "./ConnectionFormParts";
import { validSftpDisplayName, validSftpHost, validSftpPort, validSftpUsername } from "./SftpConnectionForm";
import { validMountDisplayName } from "./displayText";
import { ftpsFormSentBeforeTrustKey } from "./ftpsTrust";

const encoder = new TextEncoder();
const utf8Bytes = (value: string) => encoder.encode(value).length;

/** RFC 4217 explicit FTPS and the implicit port-990 convention. */
export const FTPS_DEFAULT_PORTS: Readonly<Record<FtpsModeV1, number>> = { explicit: 21, implicit: 990 };

/**
 * The native admission rules (`ftps_settings.rs`), checked before the native
 * sheet opens so a typo is reported here. Native validation remains the
 * authority.
 *
 * A host is the SFTP host rule (a DNS name of letters, digits, '.', '-' and
 * '_', or an IPv6 literal without brackets or zone) that is also a TLS server
 * name rustls accepts: DNS labels of 1–63 characters that neither start nor
 * end with '-', one optional trailing '.', and a last label that is not all
 * digits unless the whole host is an IPv4 address without leading zeros.
 */
export function validFtpsHost(host: string): boolean {
  if (!validSftpHost(host)) return false;
  // validSftpHost already admits a ':' only for an IPv6 literal.
  if (host.includes(":")) return true;
  return validTlsDnsName(host) || validIpv4Literal(host);
}

function validTlsDnsName(host: string): boolean {
  const name = host.endsWith(".") ? host.slice(0, -1) : host;
  if (name.length === 0) return false;
  const labels = name.split(".");
  if (!labels.every((label) => label.length >= 1 && label.length <= 63
    && /^[A-Za-z0-9_-]+$/.test(label) && !label.startsWith("-") && !label.endsWith("-"))) {
    return false;
  }
  return !/^[0-9]+$/.test(labels[labels.length - 1]);
}

function validIpv4Literal(text: string): boolean {
  const octets = text.split(".");
  return octets.length === 4 && octets.every((octet) => /^(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)$/.test(octet));
}

/** The RFC 1635 anonymous login names; D7 provides no anonymous profile. */
export function anonymousFtpsUsername(username: string): boolean {
  return /^(anonymous|ftp)$/i.test(username);
}

/**
 * The SFTP user-name rule (1–128 ASCII letters, digits, '.', '_', '-', '@'
 * and '\\', not starting with '-'), which can never put CR, LF or NUL on an
 * FTP control line, minus the anonymous login names.
 */
export function validFtpsUsername(username: string): boolean {
  return validSftpUsername(username) && !anonymousFtpsUsername(username);
}

/**
 * An FTPS Connection's name follows the SFTP rule, native's full rule (WP11b
 * review F11): it is shown in native sheets.
 */
export function validFtpsDisplayName(name: string): boolean {
  return validSftpDisplayName(name);
}

export const validFtpsPort = validSftpPort;

/**
 * `/`, or `/` and non-empty components other than `.` and `..`; no trailing
 * `/`, NUL, CR or LF (no FTP control line can carry them); never normalized.
 */
export function validFtpsAbsolutePath(path: string): boolean {
  if (!path.startsWith("/") || utf8Bytes(path) > 4096 || /[\u0000\r\n]/.test(path)) return false;
  if (path === "/") return true;
  const components = path.slice(1).split("/");
  return components.length <= 256 && components.every((component) => component !== "" && component !== "." && component !== "..");
}

/**
 * Non-secret FTPS editing (WP11b; owner D7). Saving asks the native shell to
 * collect the password in its own sheet; this form has no password,
 * certificate or fingerprint field, and nothing it holds is a secret. FTPS is
 * TLS only: there is no plaintext mode and no anonymous profile. Every access
 * edit enters a new password.
 */
export function FtpsConnectionForm({ mode, basis, displayName: initialName = "", config, busy, onCancel, onSubmit }: {
  mode: "create" | "edit";
  basis: FtpsConnectionFormBasis;
  displayName?: string;
  config?: FtpsConnectionSettingsV1;
  busy: boolean;
  onCancel(): void;
  onSubmit(draft: FtpsConnectionFormDraft): void;
}) {
  const { t } = useI18n();
  // The draft and its OCC expectations are one opening snapshot.
  const [opening] = useState<FtpsConnectionFormBasis>(() => ({ ...basis }));
  const stale = !sameConnectionBasis(opening, basis);
  const [displayName, setDisplayName] = useState(initialName);
  const [host, setHost] = useState(config?.host ?? "");
  const [tlsMode, setTlsMode] = useState<FtpsModeV1>(config?.mode ?? "explicit");
  const [port, setPort] = useState(config?.port ?? FTPS_DEFAULT_PORTS[config?.mode ?? "explicit"]);
  const [username, setUsername] = useState(config?.username ?? "");
  const [failure, setFailure] = useState<string | null>(null);
  const failureRef = useRef<HTMLDivElement>(null);
  useEffect(() => { if (failure) failureRef.current?.focus(); }, [failure]);
  const endpointChanged = config !== undefined && (config.host !== host || config.port !== port);
  // A port still at the previous mode's default follows the mode; a port the
  // user chose stays.
  const chooseMode = (next: FtpsModeV1) => {
    if (port === FTPS_DEFAULT_PORTS[tlsMode]) setPort(FTPS_DEFAULT_PORTS[next]);
    setTlsMode(next);
  };
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy || stale) return;
    if (mode === "create" && !validFtpsDisplayName(displayName)) {
      setFailure(t("connections.form.nameRefused"));
      return;
    }
    if (anonymousFtpsUsername(username)) {
      setFailure(t("connections.ftp.anonymousRefused"));
      return;
    }
    if (!validFtpsHost(host) || !validFtpsPort(port) || !validFtpsUsername(username)) {
      setFailure(t("connections.ftp.bounds"));
      return;
    }
    setFailure(null);
    const next: FtpsConnectionSettingsV1 = { schemaVersion: 1, host, port, mode: tlsMode, username };
    onSubmit({ protocol: "ftps", mutation: opening.kind === "createFtpsConnection"
      ? { ...opening, displayName, config: next }
      : { ...opening, config: next } });
  };
  return (
    <form className="connections-sidebar__form" onSubmit={submit} data-connection-protocol="ftps">
      <StaleDraftNotice stale={stale} />
      <fieldset className="connections-sidebar__hdfs-fields" disabled={busy || stale}>
        <legend className="visually-hidden">{t("connections.ftp.configuration")}</legend>
        {mode === "create" && <Field label={t("connections.name")}>
          <input required maxLength={256} value={displayName} onChange={(event) => setDisplayName(event.target.value)} />
        </Field>}
        <fieldset className="connections-sidebar__hdfs-group" data-ftps-mode={tlsMode}>
          <legend>{t("connections.ftp.mode")}</legend>
          <label className="connections-sidebar__checkbox">
            <input type="radio" name="ftps-mode" value="explicit"
              checked={tlsMode === "explicit"} onChange={() => chooseMode("explicit")} />
            <span>{t("connections.ftp.modeExplicit")}</span>
          </label>
          <label className="connections-sidebar__checkbox">
            <input type="radio" name="ftps-mode" value="implicit"
              checked={tlsMode === "implicit"} onChange={() => chooseMode("implicit")} />
            <span>{t("connections.ftp.modeImplicit")}</span>
          </label>
          <p className="connections-sidebar__empty-copy">{t(tlsMode === "implicit"
            ? "connections.ftp.modeImplicitHelp"
            : "connections.ftp.modeExplicitHelp")}</p>
        </fieldset>
        <div className="connections-sidebar__hdfs-endpoint">
          <Field label={t("connections.ftp.host")}>
            <input required maxLength={253} autoCapitalize="none" autoCorrect="off" spellCheck={false}
              value={host} onChange={(event) => setHost(event.target.value.trim())} />
          </Field>
          <Field label={t("connections.ftp.port")}>
            <input required type="number" min={1} max={65535} step={1}
              value={Number.isNaN(port) ? "" : port} onChange={(event) => setPort(event.target.valueAsNumber)} />
          </Field>
        </div>
        <p className="connections-sidebar__empty-copy">{t("connections.ftp.hostHelp")}</p>
        <Field label={t("connections.ftp.username")}>
          <input required maxLength={128} autoCapitalize="none" autoCorrect="off" spellCheck={false}
            value={username} onChange={(event) => setUsername(event.target.value)} />
        </Field>
        <p className="connections-sidebar__empty-copy">{t("connections.ftp.usernameHelp")}</p>
      </fieldset>
      <div className="connections-sidebar__notice" data-credential-source="ftpsNativeSheet">
        <strong>{t("connections.ftp.nativeCredentialTitle")}</strong>
        <span>{t(mode === "edit" ? "connections.ftp.replaceCredentialMessage" : "connections.ftp.nativeCredentialMessage")}</span>
      </div>
      <div className="connections-sidebar__notice">
        <strong>{t("connections.ftp.certificateTitle")}</strong>
        <span>{t(endpointChanged ? "connections.ftp.certificateEndpointChanged" : "connections.ftp.certificateMessage")}</span>
        <span>{t(ftpsFormSentBeforeTrustKey(tlsMode))}</span>
      </div>
      <FormFailure message={failure} focusRef={failureRef} />
      <FormActions busy={busy} submitDisabled={stale} onCancel={onCancel}
        submitLabel={t("connections.ftp.enterPasswordAndSave")} />
    </form>
  );
}

/** One literal absolute server path; saving performs no remote check. */
export function FtpsMountForm({ basis, mountedRoot, busy, onCancel, onSubmit }: {
  basis: FtpsMountFormBasis;
  mountedRoot?: MountedRootProjection;
  busy: boolean;
  onCancel(): void;
  onSubmit(draft: FtpsMountFormDraft, mountId?: string): void;
}) {
  const { t } = useI18n();
  const [opening] = useState<FtpsMountFormBasis>(() => ({ ...basis }));
  const stale = opening.expectedDocumentRevision !== basis.expectedDocumentRevision
    || opening.connectionId !== basis.connectionId
    || opening.expectedConnectionRevision !== basis.expectedConnectionRevision
    || opening.mountId !== basis.mountId;
  const [displayName, setDisplayName] = useState(mountedRoot?.displayName ?? "");
  const [absolutePath, setAbsolutePath] = useState(mountedRoot?.root.protocol === "ftps" ? mountedRoot.root.config.absolutePath : "/");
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
    if (!validFtpsAbsolutePath(absolutePath)) {
      setFailure(t("connections.ftp.pathBounds"));
      return;
    }
    setFailure(null);
    const mutation: FtpsMountFormDraft["mutation"] = opening.mountId === undefined
      ? { kind: "createFtpsMountedRoot", expectedDocumentRevision: opening.expectedDocumentRevision,
          connectionId: opening.connectionId, displayName, root: { absolutePath } }
      : { kind: "updateFtpsMountedRoot", expectedDocumentRevision: opening.expectedDocumentRevision,
          mountId: opening.mountId, displayName, root: { absolutePath } };
    onSubmit({ protocol: "ftps", mutation }, opening.mountId);
  };
  return <form className="connections-sidebar__form" onSubmit={submit} data-connection-protocol="ftps">
    <RouteHeader title={mountedRoot ? t("connections.editMount") : t("connections.addMount")} onBack={onCancel} />
    <StaleDraftNotice stale={stale} />
    <fieldset className="connections-sidebar__hdfs-fields" disabled={busy || stale}>
      <legend className="visually-hidden">{t("connections.ftp.mountedPath")}</legend>
      <Field label={t("connections.mountName")}><input required maxLength={256} value={displayName} onChange={(event) => setDisplayName(event.target.value)} /></Field>
      <Field label={t("connections.ftp.absolutePath")}><input required maxLength={4096} autoCapitalize="none" autoCorrect="off" spellCheck={false} value={absolutePath} onChange={(event) => setAbsolutePath(event.target.value)} /></Field>
      <p className="connections-sidebar__empty-copy">{t("connections.ftp.literalPath")}</p>
    </fieldset>
    <FormFailure message={failure} focusRef={failureRef} />
    <FormActions busy={busy} submitDisabled={stale} onCancel={onCancel} submitLabel={t("connections.save")} />
  </form>;
}

function sameConnectionBasis(opening: FtpsConnectionFormBasis, current: FtpsConnectionFormBasis): boolean {
  if (opening.expectedDocumentRevision !== current.expectedDocumentRevision) return false;
  if (opening.kind === "createFtpsConnection") {
    return current.kind === "createFtpsConnection" && opening.presentationOrder === current.presentationOrder;
  }
  return current.kind === "replaceFtpsConnectionAccess"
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
