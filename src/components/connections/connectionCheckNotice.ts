import type { ConnectionAvailability, ConnectionProjection } from "../../api";
import type { MessageKey } from "../../i18n";
import type { HdfsCheckFailureClass, HdfsCheckFailureReason, HdfsConnectionCheckOutcome } from "../../generated/wire/types";

export const HDFS_CHECK_FAILURE_REASONS = {
  authority: "connections.hdfs.check.reason.authority",
  credential: "connections.hdfs.check.reason.credential",
  dnsNotImplemented: "connections.hdfs.check.reason.dnsNotImplemented",
  canceled: "connections.hdfs.check.reason.canceled",
  revoked: "connections.hdfs.check.reason.revoked",
  deadline: "connections.hdfs.check.reason.deadline",
  clock: "connections.hdfs.check.reason.clock",
  entropy: "connections.hdfs.check.reason.entropy",
  funding: "connections.hdfs.check.reason.funding",
  authPaused: "connections.hdfs.check.authPaused",
  automaticPaused: "connections.hdfs.check.reason.automaticPaused",
  rateLimited: "connections.hdfs.check.reason.rateLimited",
  backoff: "connections.hdfs.check.reason.backoff",
  preauthentication: "connections.hdfs.check.reason.preauthentication",
  clientUnknown: "connections.hdfs.check.reason.clientUnknown",
  clientRevoked: "connections.hdfs.check.reason.clientRevoked",
  keyExpired: "connections.hdfs.check.reason.keyExpired",
  asReplyRejected: "connections.hdfs.check.reason.asReplyRejected",
  clockSkew: "connections.hdfs.check.reason.clockSkew",
  enctypePolicy: "connections.hdfs.check.reason.enctypePolicy",
  otherRefusal: "connections.hdfs.check.reason.otherRefusal",
  taskFailed: "connections.hdfs.check.reason.taskFailed",
  authentication: "connections.hdfs.check.reason.authentication",
  nameNode: "connections.hdfs.check.reason.nameNode",
  unsupportedPath: "connections.hdfs.check.reason.unsupportedPath",
  protocol: "connections.hdfs.check.reason.protocol",
  discoveryRequests: "connections.hdfs.check.reason.discoveryRequests",
  discoveryBytes: "connections.hdfs.check.reason.discoveryBytes",
} satisfies Record<HdfsCheckFailureReason, MessageKey>;

export const HDFS_CHECK_FAILURE_CLASSES = {
  network: "connections.hdfs.check.failure.network",
  authentication: "connections.hdfs.check.failure.authentication",
  environmentPolicy: "connections.hdfs.check.failure.environmentPolicy",
  protection: "connections.hdfs.check.failure.protection",
  permission: "connections.hdfs.check.failure.permission",
  source: "connections.hdfs.check.failure.source",
  limit: "connections.hdfs.check.failure.limit",
  credentialUnavailable: "connections.hdfs.check.failure.credentialUnavailable",
  revoked: "connections.hdfs.check.failure.revoked",
  canceled: "connections.hdfs.check.failure.canceled",
  internal: "connections.hdfs.check.failure.internal",
} satisfies Record<HdfsCheckFailureClass, MessageKey>;

export function hdfsConnectionCheckNoticeKey(outcome: HdfsConnectionCheckOutcome): MessageKey {
  switch (outcome.kind) {
    case "succeeded": return "connections.hdfs.check.succeeded";
    case "authPaused": return "connections.hdfs.check.authPaused";
    case "failed": return HDFS_CHECK_FAILURE_CLASSES[outcome.failure.class];
  }
}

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
