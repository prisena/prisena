import type {
  ConnectionProjection,
  FtpsCertificateObservationProjection,
  FtpsCertificateTrustV1,
  FtpsModeV1,
  FtpsMountedRootCheckOutcome,
} from "../../generated/wire/types";
import type { MessageKey } from "../../i18n";

/**
 * What the certificate trust panel shows for one FTPS Connection (WP11b;
 * owner D7 on map #912), derived only from the native projection.
 *
 * The native registry records a TLS handshake that stopped at the server's
 * certificate, before `USER`/`PASS`, as an opaque observation; this module
 * never builds, edits or compares a certificate or fingerprint itself. An
 * observation counts only while it belongs to the Connection's current
 * endpoint and trust epoch, and a trust record only while it names that
 * endpoint, so a stale one is neither shown nor offered for confirmation.
 */
export type FtpsTrustState =
  /** No certificate is trusted and none has been seen: the first connection stops to show it. */
  | { kind: "untrusted" }
  /** The server's certificate was seen once; no user name or password is sent until it is confirmed. */
  | { kind: "firstContact"; observation: FtpsCertificateObservationProjection }
  /** A confirmed certificate; `matchedAtUnixMs` when this process last saw it match. */
  | { kind: "trusted"; trust: FtpsCertificateTrustV1; matchedAtUnixMs?: number }
  /** The server presented another certificate (a renewal too): connections stay stopped until verified. */
  | { kind: "changed"; trust: FtpsCertificateTrustV1; observation: FtpsCertificateObservationProjection };

export function ftpsTrustState(connection: ConnectionProjection): FtpsTrustState | null {
  if (connection.access.protocol !== "ftps") return null;
  const { host, port } = connection.access.config;
  // A trust record of another endpoint is never this server's trusted
  // certificate (the registry decoder refuses one; this stays defensive).
  const trust = connection.certificateTrust?.host === host && connection.certificateTrust.port === port
    ? connection.certificateTrust
    : undefined;
  const epoch = trust?.trustEpoch ?? 0;
  const observation = connection.certificateObservation;
  const current = observation
    && observation.host === host
    && observation.port === port
    && observation.trustEpoch === epoch
    ? observation
    : undefined;
  if (current?.kind === "changed" && trust) return { kind: "changed", trust, observation: current };
  if (current?.kind === "firstContact" && !trust) return { kind: "firstContact", observation: current };
  if (trust) {
    return connection.certificateMatchedAtUnixMs === undefined
      ? { kind: "trusted", trust }
      : { kind: "trusted", trust, matchedAtUnixMs: connection.certificateMatchedAtUnixMs };
  }
  return { kind: "untrusted" };
}

/** Whether a native observation awaits the user's decision. */
export function ftpsTrustBlocksConnections(state: FtpsTrustState | null): boolean {
  return state?.kind === "firstContact" || state?.kind === "changed";
}

/** The opaque reference the native sheet may confirm, when one is current. */
export function confirmableCertificate(state: FtpsTrustState | null): FtpsCertificateObservationProjection | null {
  return state?.kind === "firstContact" || state?.kind === "changed" ? state.observation : null;
}

export const FTPS_TRUST_MESSAGES = {
  untrusted: "connections.ftp.trust.untrusted",
  firstContact: "connections.ftp.trust.firstContact",
  trusted: "connections.ftp.trust.trusted",
  changed: "connections.ftp.trust.changed",
} as const satisfies Record<FtpsTrustState["kind"], MessageKey>;

export const FTPS_TRUST_DETAILS = {
  untrusted: "connections.ftp.trust.untrustedDetail",
  firstContact: "connections.ftp.trust.firstContactDetail",
  trusted: "connections.ftp.trust.trustedDetail",
  changed: "connections.ftp.trust.changedDetail",
} as const satisfies Record<FtpsTrustState["kind"], MessageKey>;

/** How a TLS session starts, in words for a label beside the endpoint. */
export function ftpsModeKey(mode: FtpsModeV1): MessageKey {
  return mode === "implicit" ? "connections.ftp.modeImplicit" : "connections.ftp.modeExplicit";
}

/** What reaches the server before its certificate is checked, in this mode. */
export function ftpsSentBeforeTrustKey(mode: FtpsModeV1): MessageKey {
  return mode === "implicit" ? "connections.ftp.sentBeforeTrustImplicit" : "connections.ftp.sentBeforeTrustExplicit";
}

/** `host:port`, with an IPv6 literal bracketed. */
export function ftpsEndpointLabel(host: string, port: number): string {
  return `${host.includes(":") ? `[${host}]` : host}:${port}`;
}

/** The mounted location as one URL-like label; a literal path, never decoded. */
export function ftpsLocationLabel(connection: ConnectionProjection, absolutePath: string): string {
  if (connection.access.protocol !== "ftps") return absolutePath;
  const { host, port, username } = connection.access.config;
  return `ftps://${username}@${ftpsEndpointLabel(host, port)}${absolutePath}`;
}

export interface FtpsRootCheckPresentation {
  tone: "success" | "warning" | "error";
  message: MessageKey;
  /** How complete the listing it saw was, for a directory. */
  completeness?: MessageKey;
  /** Names the first batch held, for a directory (counted, never shown). */
  entries?: number;
}

/**
 * One FTPS Mounted Root Check outcome in words. A directory is at most what
 * the server reported; 550 and a refusal prove nothing either way.
 */
export function ftpsRootCheckPresentation(outcome: FtpsMountedRootCheckOutcome): FtpsRootCheckPresentation {
  switch (outcome.kind) {
    case "directory":
      switch (outcome.completeness) {
        case "serverReported":
          return { tone: "success", message: "connections.ftp.check.directory",
            completeness: "connections.ftp.check.serverReported", entries: outcome.entries };
        case "knownTruncated":
          return { tone: "warning", message: "connections.ftp.check.directory",
            completeness: "connections.ftp.check.knownTruncated", entries: outcome.entries };
        case "firstBatchOnly":
          return { tone: "success", message: "connections.ftp.check.directory",
            completeness: "connections.ftp.check.firstBatchOnly", entries: outcome.entries };
      }
      break;
    case "indeterminate":
      return {
        tone: "warning",
        message: outcome.issue.code === "permissionDenied"
          ? "connections.ftp.check.permissionDenied"
          : "connections.ftp.check.indeterminate",
      };
    case "notQualified":
      return { tone: "error", message: FTPS_FINDING_MESSAGES[outcome.finding] };
    case "refused":
      return { tone: "warning", message: ftpsRefusalMessage(outcome.issue.code) };
  }
  return { tone: "warning", message: "connections.ftp.check.refused" };
}

const FTPS_FINDING_MESSAGES = {
  machineListingUnavailable: "connections.ftp.check.machineListingUnavailable",
  tlsRefused: "connections.ftp.check.tlsRefused",
  dataProtectionRefused: "connections.ftp.check.dataProtectionRefused",
} as const satisfies Record<Extract<FtpsMountedRootCheckOutcome, { kind: "notQualified" }>["finding"], MessageKey>;

function ftpsRefusalMessage(code: string): MessageKey {
  switch (code) {
    case "trustChanged": return "connections.ftp.check.refusedTrust";
    case "credentialUnavailable": return "connections.ftp.check.refusedCredential";
    case "unauthorized": return "connections.ftp.check.refusedLogin";
    case "endpointUnavailable": return "connections.ftp.check.refusedEndpoint";
    case "limit": return "connections.ftp.check.refusedBudget";
    case "operationExpired": return "connections.ftp.check.refusedTimeout";
    case "continuationInvalid": return "connections.ftp.check.refusedChanged";
    case "unsupportedPath": return "connections.ftp.check.refusedRequest";
    default: return "connections.ftp.check.refused";
  }
}
