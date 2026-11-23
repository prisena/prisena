import { useState, type FormEvent } from "react";
import { utf8ByteLength } from "../../api/wire";
import type { ConnectionMutation, ConnectionProjection, MountedRootProjection,
  SftpAuthenticationMethodV1, SftpConnectionSettingsV1 } from "../../generated/wire/types";
import { useI18n } from "../../i18n";
import { validMountDisplayName, validSheetDisplayName } from "./displayText";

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
  if (!path.startsWith("/") || utf8ByteLength(path) > 4096 || path.includes("\u0000")) return false;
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

export function SftpConnectionForm({
  connection, documentRevision, disabled, busy, submit,
}: FormControls & { connection?: ConnectionProjection }) {
  const { t } = useI18n();
  const previous = connection?.access.protocol === "sftp" ? connection.access.config : undefined;
  const [revision] = useState(documentRevision);
  const [name, setName] = useState(connection?.displayName ?? "");
  const [host, setHost] = useState(previous?.host ?? "");
  const [portText, setPort] = useState(String(previous?.port ?? 22));
  const [username, setUsername] = useState(previous?.username ?? "");
  const [authentication, setAuthentication] = useState<SftpAuthenticationMethodV1>(previous?.authentication ?? "openSshPrivateKey");
  const port = /^[0-9]{1,5}$/.test(portText) ? Number(portText) : NaN;
  const stale = revision !== documentRevision;
  const allowed = !disabled && !stale && validSftpDisplayName(name)
    && validSftpHost(host) && validSftpPort(port) && validSftpUsername(username);

  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!allowed) return;
    const config: SftpConnectionSettingsV1 = { schemaVersion: 1, host, port, username, authentication };
    submit(revision, connection ? {
      kind: "updateSftpConnection",
      connectionId: connection.connectionId,
      expectedConnectionRevision: connection.connectionRevision,
      displayName: name,
      config,
    } : { kind: "createSftpConnection", displayName: name, config });
  }

  return <form className="connections-sidebar__route connections-sidebar__form" onSubmit={save}>
    <label>{t("connections.name")}<input value={name} onChange={(event) => setName(event.target.value)}
      maxLength={256} disabled={disabled} required /></label>
    <label>{t("connections.sftp.host")}<input value={host} onChange={(event) => setHost(event.target.value)}
      maxLength={253} spellCheck={false} autoCapitalize="none" disabled={disabled} required /></label>
    <label>{t("connections.sftp.port")}<input value={portText} onChange={(event) => setPort(event.target.value)}
      inputMode="numeric" maxLength={5} disabled={disabled} required /></label>
    <label>{t("connections.sftp.username")}<input value={username} onChange={(event) => setUsername(event.target.value)}
      maxLength={128} spellCheck={false} autoCapitalize="none" disabled={disabled} required /></label>
    <label>{t("connections.sftp.authentication")}<select value={authentication} disabled={disabled}
      onChange={(event) => setAuthentication(event.target.value === "password" ? "password" : "openSshPrivateKey")}>
      <option value="openSshPrivateKey">{t("connections.sftp.methodPrivateKey")}</option>
      <option value="password">{t("connections.sftp.methodPassword")}</option>
    </select></label>
    <p className="connections-sidebar__empty-copy">{t(connection ? "connections.sftp.replaceCredentialMessage" : "connections.sftp.nativeCredentialMessage")}</p>
    {stale && <p role="alert" className="connections-sidebar__notice is-warning">{t("connections.staleSettingsDocument")}</p>}
    <div className="connections-sidebar__actions">
      <button type="submit" className="is-primary" disabled={!allowed} aria-busy={busy}>
        {t(authentication === "password" ? "connections.sftp.enterPasswordAndSave" : "connections.sftp.chooseKeyAndSave")}
      </button>
    </div>
  </form>;
}

export function SftpMountedRootForm({
  connectionId, mount, documentRevision, disabled, busy, submit,
}: FormControls & { connectionId: string; mount?: MountedRootProjection }) {
  const { t } = useI18n();
  const previous = mount?.root.protocol === "sftp" ? mount.root.config : undefined;
  const [revision] = useState(documentRevision);
  const [name, setName] = useState(mount?.displayName ?? "");
  const [absolutePath, setAbsolutePath] = useState(previous?.absolutePath ?? "/");
  const stale = revision !== documentRevision;
  const allowed = !disabled && !stale && validMountDisplayName(name) && validSftpAbsolutePath(absolutePath);

  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!allowed) return;
    const root = { absolutePath };
    submit(revision, mount ? { kind: "updateSftpMountedRoot", mountId: mount.mountId, displayName: name, root }
      : { kind: "createSftpMountedRoot", connectionId, displayName: name, root });
  }

  return <form className="connections-sidebar__route connections-sidebar__form" onSubmit={save}>
    <label>{t("connections.mountName")}<input value={name} onChange={(event) => setName(event.target.value)}
      maxLength={256} disabled={disabled} required /></label>
    <label>{t("connections.sftp.absolutePath")}<input value={absolutePath} onChange={(event) => setAbsolutePath(event.target.value)}
      maxLength={4096} disabled={disabled} spellCheck={false} autoCapitalize="none" required /></label>
    <p className="connections-sidebar__empty-copy">{t("connections.sftp.literalPath")}</p>
    {stale && <p role="alert" className="connections-sidebar__notice is-warning">{t("connections.staleSettingsDocument")}</p>}
    <div className="connections-sidebar__actions">
      <button type="submit" className="is-primary" disabled={!allowed} aria-busy={busy}>{t("connections.saveMount")}</button>
    </div>
  </form>;
}
