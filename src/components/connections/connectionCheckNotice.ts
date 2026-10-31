import type { ConnectionAvailability, ConnectionProjection } from "../../api";
import type { MessageKey } from "../../i18n";

/** A completed local Check is successful only when credentials are ready. */
const checkNotices = {
  ready: "connections.checkLocalOnly",
  unchecked: "connections.checkUnchecked",
  missing: "connections.checkMissing",
  locked: "connections.checkLocked",
  expired: "connections.checkExpired",
  unavailable: "connections.checkUnavailable",
  misconfigured: "connections.checkMisconfigured",
  revoked: "connections.checkRevoked",
} satisfies Record<ConnectionAvailability, MessageKey>;

/**
 * The notice for a completed Check. An SFTP Check is local only: it reads
 * the vault envelope and a key's header, and connects to no server (WP10b).
 * So is an FTPS Check: it decodes the vault's password envelope (WP11b).
 */
export function connectionCheckNoticeKey(
  availability: ConnectionAvailability,
  protocol?: ConnectionProjection["access"]["protocol"],
): MessageKey {
  if (protocol === "sftp" && availability === "ready") return "connections.sftp.checkLocalOnly";
  if (protocol === "ftps" && availability === "ready") return "connections.ftp.checkLocalOnly";
  return checkNotices[availability];
}
