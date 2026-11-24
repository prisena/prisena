import { useState, type FormEvent } from "react";
import type { ConnectionMutation, ConnectionProjection, FtpsConnectionSettingsV1, FtpsModeV1, MountedRootProjection } from "../../generated/wire/types";
import { useI18n } from "../../i18n";
import { validSftpDisplayName, validSftpHost, validSftpPort, validSftpUsername } from "./SftpConnectionForm";
import { validMountDisplayName } from "./displayText";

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

interface FormControls {
  documentRevision: number;
  disabled: boolean;
  busy: boolean;
  submit(revision: number, mutation: ConnectionMutation): void;
}

export function FtpsConnectionForm({
  connection, documentRevision, disabled, busy, submit,
}: FormControls & { connection?: ConnectionProjection }) {
  const { t } = useI18n();
  const previous = connection?.access.protocol === "ftps" ? connection.access.config : undefined;
  const [revision] = useState(documentRevision);
  const [name, setName] = useState(connection?.displayName ?? "");
  const [host, setHost] = useState(previous?.host ?? "");
  const [portText, setPort] = useState(String(previous?.port ?? FTPS_DEFAULT_PORTS.explicit));
  const [username, setUsername] = useState(previous?.username ?? "");
  const [mode, setMode] = useState<FtpsModeV1>(previous?.mode ?? "explicit");
  const port = /^[0-9]{1,5}$/.test(portText) ? Number(portText) : NaN;
  const stale = revision !== documentRevision;
  const allowed = !disabled && !stale && validFtpsDisplayName(name)
    && validFtpsHost(host) && validFtpsPort(port) && validFtpsUsername(username);

  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!allowed) return;
    const config: FtpsConnectionSettingsV1 = { schemaVersion: 1, host, port, username, mode };
    submit(revision, connection ? {
      kind: "updateFtpsConnection",
      connectionId: connection.connectionId,
      expectedConnectionRevision: connection.connectionRevision,
      displayName: name,
      config,
    } : { kind: "createFtpsConnection", displayName: name, config });
  }

  return <form className="connections-sidebar__route connections-sidebar__form" onSubmit={save}>
    <label>{t("connections.name")}<input value={name} onChange={(event) => setName(event.target.value)}
      maxLength={256} disabled={disabled} required /></label>
    <label>{t("connections.ftp.host")}<input value={host} onChange={(event) => setHost(event.target.value)}
      maxLength={253} spellCheck={false} autoCapitalize="none" disabled={disabled} required /></label>
    <label>{t("connections.ftp.port")}<input value={portText} onChange={(event) => setPort(event.target.value)}
      inputMode="numeric" maxLength={5} disabled={disabled} required /></label>
    <label>{t("connections.ftp.username")}<input value={username} onChange={(event) => setUsername(event.target.value)}
      maxLength={128} spellCheck={false} autoCapitalize="none" disabled={disabled} required /></label>
    <label>{t("connections.ftp.mode")}<select value={mode} disabled={disabled} onChange={(event) => {
      const next = event.target.value === "implicit" ? "implicit" : "explicit";
      if (portText === String(FTPS_DEFAULT_PORTS[mode])) setPort(String(FTPS_DEFAULT_PORTS[next]));
      setMode(next);
    }}>
      <option value="explicit">{t("connections.ftp.modeExplicit")}</option>
      <option value="implicit">{t("connections.ftp.modeImplicit")}</option>
    </select></label>
    {anonymousFtpsUsername(username) && <p role="alert" className="connections-sidebar__notice is-warning">
      {t("connections.ftp.anonymousRefused")}
    </p>}
    <p className="connections-sidebar__empty-copy">{t(connection ? "connections.ftp.replaceCredentialMessage" : "connections.ftp.nativeCredentialMessage")}</p>
    {stale && <p role="alert" className="connections-sidebar__notice is-warning">{t("connections.staleSettingsDocument")}</p>}
    <div className="connections-sidebar__actions">
      <button type="submit" className="is-primary" disabled={!allowed} aria-busy={busy}>
        {t("connections.ftp.enterPasswordAndSave")}
      </button>
    </div>
  </form>;
}

export function FtpsMountedRootForm({
  connectionId, mount, documentRevision, disabled, busy, submit,
}: FormControls & { connectionId: string; mount?: MountedRootProjection }) {
  const { t } = useI18n();
  const previous = mount?.root.protocol === "ftps" ? mount.root.config : undefined;
  const [revision] = useState(documentRevision);
  const [name, setName] = useState(mount?.displayName ?? "");
  const [absolutePath, setAbsolutePath] = useState(previous?.absolutePath ?? "/");
  const stale = revision !== documentRevision;
  const allowed = !disabled && !stale && validMountDisplayName(name) && validFtpsAbsolutePath(absolutePath);

  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!allowed) return;
    const root = { absolutePath };
    submit(revision, mount ? { kind: "updateFtpsMountedRoot", mountId: mount.mountId, displayName: name, root }
      : { kind: "createFtpsMountedRoot", connectionId, displayName: name, root });
  }

  return <form className="connections-sidebar__route connections-sidebar__form" onSubmit={save}>
    <label>{t("connections.mountName")}<input value={name} onChange={(event) => setName(event.target.value)}
      maxLength={256} disabled={disabled} required /></label>
    <label>{t("connections.ftp.absolutePath")}<input value={absolutePath} onChange={(event) => setAbsolutePath(event.target.value)}
      maxLength={4096} disabled={disabled} spellCheck={false} autoCapitalize="none" required /></label>
    <p className="connections-sidebar__empty-copy">{t("connections.ftp.literalPath")}</p>
    {stale && <p role="alert" className="connections-sidebar__notice is-warning">{t("connections.staleSettingsDocument")}</p>}
    <div className="connections-sidebar__actions">
      <button type="submit" className="is-primary" disabled={!allowed} aria-busy={busy}>{t("connections.saveMount")}</button>
    </div>
  </form>;
}
