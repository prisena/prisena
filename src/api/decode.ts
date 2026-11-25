import type { WorkspaceRootSummary } from "../generated/wire/types";
import { validateWorkspaceRootSummary } from "../generated/wire/validators";
import { BUILD_REMOTE_SOURCES } from "../buildSelection";
import { isS3Transport, isStockHdfsTransport } from "../workbench/sourceAccessPresentation";
import { validateWire } from "./wire";

export function decodeWorkspaceRoot(value: unknown): WorkspaceRootSummary {
  const root = validateWire(value, validateWorkspaceRootSummary, "Workspace Root");
  if (root.kind === "localDirectory" && root.remote === undefined) return root;
  if (BUILD_REMOTE_SOURCES && root.kind === "objectStore" && root.remote) {
    const { transport, fileOpen } = root.remote;
    if (isS3Transport(transport) && (fileOpen.kind === "direct" || fileOpen.kind === "none")) return root;
  }
  if (BUILD_REMOTE_SOURCES && root.kind === "remoteDirectory" && root.remote) {
    const { transport, fileOpen } = root.remote;
    const fileTransfer = transport === "sshPinnedHostKey" || transport === "ftpsPinnedCertificate";
    if ((isStockHdfsTransport(transport) && fileOpen.kind === "direct")
      || (fileTransfer && fileOpen.kind === "copy")
      || ((fileTransfer || transport === "hdfsKerberos") && fileOpen.kind === "none")) return root;
  }
  throw new Error("Workspace Root has an unavailable source");
}

/** A caller's own non-negative safe integer, refused before any native call. */
export function requiredNonNegativeInteger(value: unknown, field: string): number {
  if (!Number.isSafeInteger(value) || (value as number) < 0) {
    throw new Error(`Native response returned an invalid ${field}`);
  }
  return value as number;
}
