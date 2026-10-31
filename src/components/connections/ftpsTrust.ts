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

/**
 * What reached the server before its certificate was checked, in this mode
 * (WP11b review F5/P2-5): for a control connection's first contact or change
 * only, never for a data connection.
 */
export function ftpsSentBeforeTrustKey(mode: FtpsModeV1): MessageKey {
  return mode === "implicit" ? "connections.ftp.sentBeforeTrustImplicit" : "connections.ftp.sentBeforeTrustExplicit";
}

/** The same facts as `ftpsSentBeforeTrustKey`, for a form that is not yet connected. */
export function ftpsFormSentBeforeTrustKey(mode: FtpsModeV1): MessageKey {
  return mode === "implicit" ? "connections.ftp.sentBeforeTrustFormImplicit" : "connections.ftp.sentBeforeTrustFormExplicit";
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
  /** How much of a listing it saw (directory or interrupted listing). */
  completeness?: MessageKey;
  /** Names it saw, for a listing (counted, never shown). */
  entries?: number;
  /** Why a known truncation is not a complete server report, one key each. */
  truncation?: MessageKey[];
  /** Names Prisena omitted, when a known truncation names them. */
  omittedNames?: number;
}

/**
 * One FTPS Mounted Root Check outcome in words (WP11b; review fixes F1, F1b,
 * F4, F5, F9, P1-1, P2-1). A directory is at most what the server reported;
 * a listing without an authenticated end is never a success; 550 proves
 * nothing either way; every refusal names its own cause.
 */
export function ftpsRootCheckPresentation(outcome: FtpsMountedRootCheckOutcome): FtpsRootCheckPresentation {
  switch (outcome.kind) {
    case "directory":
      switch (outcome.completeness) {
        case "serverReported":
          return { tone: "success", message: "connections.ftp.check.directory",
            completeness: "connections.ftp.check.serverReported", entries: outcome.entries };
        case "knownTruncated":
          return {
            tone: "warning",
            message: "connections.ftp.check.directory",
            completeness: "connections.ftp.check.knownTruncated",
            entries: outcome.entries,
            truncation: [
              ...(outcome.serverTruncated ? ["connections.ftp.check.truncatedByServer" as const] : []),
              ...(outcome.omittedNames > 0 ? ["connections.ftp.check.namesOmitted" as const] : []),
            ],
            omittedNames: outcome.omittedNames,
          };
        case "firstBatchOnly":
          return {
            tone: "success",
            message: "connections.ftp.check.directory",
            completeness: "connections.ftp.check.firstBatchOnly",
            entries: outcome.entries,
            ...(outcome.omittedNames > 0
              ? { truncation: ["connections.ftp.check.namesOmitted" as const], omittedNames: outcome.omittedNames }
              : {}),
          };
      }
      break;
    case "notDirectory":
      return { tone: "warning", message: FTPS_NOT_DIRECTORY_MESSAGES[outcome.entryKind] };
    case "interrupted":
      return { tone: "warning", message: "connections.ftp.check.interrupted",
        completeness: "connections.ftp.check.interruptedCount", entries: outcome.entries };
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
      return { tone: "warning", message: FTPS_REFUSAL_MESSAGES[outcome.cause] };
  }
  return { tone: "warning", message: "connections.ftp.check.refused.other" };
}

const FTPS_NOT_DIRECTORY_MESSAGES = {
  file: "connections.ftp.check.notDirectory.file",
  symlink: "connections.ftp.check.notDirectory.symlink",
  unsupported: "connections.ftp.check.notDirectory.other",
  unknown: "connections.ftp.check.notDirectory.unknown",
  prefix: "connections.ftp.check.notDirectory.other",
  // A directory is never reported as not one; worded like any other type.
  directory: "connections.ftp.check.notDirectory.other",
} as const satisfies Record<Extract<FtpsMountedRootCheckOutcome, { kind: "notDirectory" }>["entryKind"], MessageKey>;

const FTPS_FINDING_MESSAGES = {
  machineListingUnavailable: "connections.ftp.check.machineListingUnavailable",
  tlsRefused: "connections.ftp.check.tlsRefused",
  dataProtectionRefused: "connections.ftp.check.dataProtectionRefused",
  dataCertificateMismatch: "connections.ftp.check.dataCertificateMismatch",
} as const satisfies Record<Extract<FtpsMountedRootCheckOutcome, { kind: "notQualified" }>["finding"], MessageKey>;

/** One sentence per refusal cause; only the attempt budget names "4 per minute". */
export const FTPS_REFUSAL_MESSAGES = {
  certificateObserved: "connections.ftp.check.refused.certificateObserved",
  certificateAwaitingReview: "connections.ftp.check.refused.certificateAwaitingReview",
  certificateKeyNotProven: "connections.ftp.check.refused.certificateKeyNotProven",
  certificateUnusable: "connections.ftp.check.refused.certificateUnusable",
  passwordUnavailable: "connections.ftp.check.refused.passwordUnavailable",
  vaultLocked: "connections.ftp.check.refused.vaultLocked",
  signInRefused: "connections.ftp.check.refused.signInRefused",
  endpointUnavailable: "connections.ftp.check.refused.endpointUnavailable",
  attemptBudget: "connections.ftp.check.refused.attemptBudget",
  requestRate: "connections.ftp.check.refused.requestRate",
  capacity: "connections.ftp.check.refused.capacity",
  protocolLimit: "connections.ftp.check.refused.protocolLimit",
  observationCapacity: "connections.ftp.check.refused.observationCapacity",
  timedOut: "connections.ftp.check.refused.timedOut",
  connectionChanged: "connections.ftp.check.refused.connectionChanged",
  requestRefused: "connections.ftp.check.refused.requestRefused",
  other: "connections.ftp.check.refused.other",
} as const satisfies Record<Extract<FtpsMountedRootCheckOutcome, { kind: "refused" }>["cause"], MessageKey>;

/**
 * A refusal at the control connection's certificate that left (or found) an
 * observation for review: retired once that review is gone.
 */
export function ftpsCheckAwaitsCertificateReview(outcome: FtpsMountedRootCheckOutcome): boolean {
  return outcome.kind === "refused"
    && (outcome.cause === "certificateObserved" || outcome.cause === "certificateAwaitingReview");
}
