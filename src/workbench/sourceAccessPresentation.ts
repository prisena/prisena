import type { HdfsLinkProtection, HdfsProtectionFacts, HostCopyLengthBasis, HostCopyProtocol, RemoteRootFacts } from "../generated/wire/types";
import type { MessageKey } from "../i18n";
import type { SourceAccess } from "../types";

export function isStockHdfsTransport(transport: RemoteRootFacts["transport"] | undefined): transport is "hdfsSimple" | "hdfsKerberos" {
  return transport === "hdfsSimple" || transport === "hdfsKerberos";
}

export function isS3Transport(transport: RemoteRootFacts["transport"] | undefined): transport is "httpCleartext" | "httpsSystemTrust" {
  return transport === "httpCleartext" || transport === "httpsSystemTrust";
}

export function isHostRangeTransport(transport: RemoteRootFacts["transport"] | undefined): boolean {
  return isStockHdfsTransport(transport) || isS3Transport(transport);
}

/** These labels describe a typed Host copy, never a path or Revision heuristic. */
export const COPY_ACCESS_LABELS = {
  sftp: "storageBrowser.copy.accessSftp",
  ftps: "storageBrowser.copy.accessFtps",
} as const satisfies Record<HostCopyProtocol, MessageKey>;

export const COPY_LENGTH_LABELS = {
  exact: "storageBrowser.copy.lengthExact",
  streamEnd: "storageBrowser.copy.lengthStreamEnd",
} as const satisfies Record<HostCopyLengthBasis, MessageKey>;

export function capturedCopyAccessKey(access: SourceAccess | undefined): MessageKey | null {
  return access?.kind === "capturedCopy" ? COPY_ACCESS_LABELS[access.protocol] : null;
}

export function isRemoteLiveSource(access: SourceAccess | undefined): boolean {
  return access?.kind === "remote" || access?.kind === "hdfsRange";
}

export const HDFS_PROTECTION_LABELS = {
  none: "connections.hdfs.check.noProtection",
  authentication: "connections.hdfs.check.authenticationOnly",
  integrity: "connections.hdfs.check.integrity",
  privacy: "connections.hdfs.check.privacy",
} satisfies Record<HdfsLinkProtection, MessageKey>;

export function hasUnencryptedHdfsLink(facts: HdfsProtectionFacts): boolean {
  return facts.nameNode !== "privacy" || (facts.dataNode !== undefined && facts.dataNode !== "privacy");
}

/** A display hint after typed copy admission; this cannot classify a Session. */
export function capturedCopyServer(access: Extract<SourceAccess, { kind: "capturedCopy" }>, displayPath: string): string {
  try {
    const url = new URL(displayPath);
    return url.protocol === `${access.protocol}:` ? url.host : "";
  } catch { return ""; }
}
