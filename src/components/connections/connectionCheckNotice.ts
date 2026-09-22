import type { ConnectionAvailability } from "../../api";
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

export function connectionCheckNoticeKey(availability: ConnectionAvailability): MessageKey {
  return checkNotices[availability];
}
