import type {
  BrowserEntryKind,
  ConnectionProjection,
  SftpHostKeyObservationProjection,
  SftpHostKeyTrustV1,
  SftpMountedRootCheckOutcome,
} from "../../generated/wire/types";
import type { MessageKey } from "../../i18n";

/**
 * What the trust panel shows for one SFTP Connection (WP10b; owner D6 on
 * map #912), derived only from the native projection.
 *
 * The native registry records a key exchange that stopped before
 * authentication as an opaque observation; this module never builds, edits
 * or compares a key itself. An observation counts only while it belongs to
 * the Connection's current endpoint and trust epoch, so a stale one is
 * neither shown nor offered for confirmation.
 */
export type SftpTrustState =
  /** No key is trusted and none has been seen: the first connection stops to show it. */
  | { kind: "untrusted" }
  /** The server's key was seen once; nothing is sent until it is confirmed. */
  | { kind: "firstContact"; observation: SftpHostKeyObservationProjection }
  /** A confirmed key; `matchedAtUnixMs` when this process last saw it match. */
  | { kind: "trusted"; trust: SftpHostKeyTrustV1; matchedAtUnixMs?: number }
  /** The server presented another key: connections stay stopped until verified. */
  | { kind: "changed"; trust: SftpHostKeyTrustV1; observation: SftpHostKeyObservationProjection }
  /** An OpenSSH certificate: no certificate authority is trusted, so it cannot be confirmed. */
  | { kind: "certificateRefused"; trust?: SftpHostKeyTrustV1; observation: SftpHostKeyObservationProjection };

export function sftpTrustState(connection: ConnectionProjection): SftpTrustState | null {
  if (connection.access.protocol !== "sftp") return null;
  const { host, port } = connection.access.config;
  // A trust record of another endpoint is never this server's trusted key
  // (the registry decoder refuses one; this stays defensive).
  const trust = connection.hostKeyTrust?.host === host && connection.hostKeyTrust.port === port
    ? connection.hostKeyTrust
    : undefined;
  const epoch = trust?.trustEpoch ?? 0;
  const observation = connection.hostKeyObservation;
  const current = observation
    && observation.host === host
    && observation.port === port
    && observation.trustEpoch === epoch
    ? observation
    : undefined;
  if (current?.kind === "certificateRefused") {
    return trust ? { kind: "certificateRefused", trust, observation: current } : { kind: "certificateRefused", observation: current };
  }
  if (current?.kind === "changed" && trust) return { kind: "changed", trust, observation: current };
  if (current?.kind === "firstContact" && !trust) return { kind: "firstContact", observation: current };
  if (trust) {
    return connection.hostKeyMatchedAtUnixMs === undefined
      ? { kind: "trusted", trust }
      : { kind: "trusted", trust, matchedAtUnixMs: connection.hostKeyMatchedAtUnixMs };
  }
  return { kind: "untrusted" };
}

/** Whether a native observation awaits the user's decision. */
export function sftpTrustBlocksConnections(state: SftpTrustState | null): boolean {
  return state?.kind === "firstContact" || state?.kind === "changed" || state?.kind === "certificateRefused";
}

/** The opaque reference the native sheet may confirm, when one is confirmable. */
export function confirmableObservation(state: SftpTrustState | null): SftpHostKeyObservationProjection | null {
  return state?.kind === "firstContact" || state?.kind === "changed" ? state.observation : null;
}

export const SFTP_TRUST_MESSAGES = {
  untrusted: "connections.sftp.trust.untrusted",
  firstContact: "connections.sftp.trust.firstContact",
  trusted: "connections.sftp.trust.trusted",
  changed: "connections.sftp.trust.changed",
  certificateRefused: "connections.sftp.trust.certificateRefused",
} as const satisfies Record<SftpTrustState["kind"], MessageKey>;

export const SFTP_TRUST_DETAILS = {
  untrusted: "connections.sftp.trust.untrustedDetail",
  firstContact: "connections.sftp.trust.firstContactDetail",
  trusted: "connections.sftp.trust.trustedDetail",
  changed: "connections.sftp.trust.changedDetail",
  certificateRefused: "connections.sftp.trust.certificateRefusedDetail",
} as const satisfies Record<SftpTrustState["kind"], MessageKey>;

/** `host:port`, with an IPv6 literal bracketed. */
export function sftpEndpointLabel(host: string, port: number): string {
  return `${host.includes(":") ? `[${host}]` : host}:${port}`;
}

/** The mounted location as one URL-like label; a literal path, never decoded. */
export function sftpLocationLabel(connection: ConnectionProjection, absolutePath: string): string {
  if (connection.access.protocol !== "sftp") return absolutePath;
  const { host, port, username } = connection.access.config;
  return `sftp://${username}@${sftpEndpointLabel(host, port)}${absolutePath}`;
}

export interface SftpRootCheckPresentation {
  tone: "success" | "warning" | "error";
  message: MessageKey;
  /** How the server answered, when it did: `lstat` or `opendir`. */
  proof?: MessageKey;
  /** What the server reported instead of a directory. */
  entryKind?: BrowserEntryKind;
}

/**
 * One Mounted Root Check outcome in words. A directory is at most what the
 * server reported; NO_SUCH_FILE and a refusal prove nothing either way.
 */
export function sftpRootCheckPresentation(outcome: SftpMountedRootCheckOutcome): SftpRootCheckPresentation {
  const proof = (value: "lstat" | "opendir"): MessageKey => value === "lstat"
    ? "connections.sftp.check.proofLstat"
    : "connections.sftp.check.proofOpendir";
  switch (outcome.kind) {
    case "directory":
      return { tone: "success", message: "connections.sftp.check.directory", proof: proof(outcome.proof) };
    case "notDirectory":
      // LSTAT does not follow a link: the server follows it when it lists
      // the path, and Prisena does not verify where it points.
      return outcome.entryKind === "symlink"
        ? { tone: "warning", message: "connections.sftp.check.symlink", proof: proof(outcome.proof), entryKind: outcome.entryKind }
        : {
            tone: "error",
            message: outcome.entryKind === "file" ? "connections.sftp.check.file" : "connections.sftp.check.otherKind",
            proof: proof(outcome.proof),
            entryKind: outcome.entryKind,
          };
    case "indeterminate":
      return {
        tone: "warning",
        message: outcome.issue.code === "permissionDenied"
          ? "connections.sftp.check.permissionDenied"
          : "connections.sftp.check.indeterminate",
        proof: proof(outcome.proof),
      };
    case "refused":
      return { tone: "warning", message: sftpRefusalMessage(outcome.issue.code) };
  }
}

function sftpRefusalMessage(code: string): MessageKey {
  switch (code) {
    case "trustChanged": return "connections.sftp.check.refusedTrust";
    case "credentialUnavailable": return "connections.sftp.check.refusedCredential";
    case "unauthorized": return "connections.sftp.check.refusedLogin";
    case "endpointUnavailable": return "connections.sftp.check.refusedEndpoint";
    case "limit": return "connections.sftp.check.refusedBudget";
    case "operationExpired": return "connections.sftp.check.refusedTimeout";
    case "continuationInvalid": return "connections.sftp.check.refusedChanged";
    default: return "connections.sftp.check.refused";
  }
}
