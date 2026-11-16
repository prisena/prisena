import type { WorkspaceRootSummary } from "../generated/wire/types";
import { validateWorkspaceRootSummary } from "../generated/wire/validators";
import { validateWire } from "./wire";

export function decodeWorkspaceRoot(value: unknown): WorkspaceRootSummary {
  const root = validateWire(value, validateWorkspaceRootSummary, "Workspace Root");
  if (root.kind !== "localDirectory" || root.remote !== undefined) {
    throw new Error("Workspace Root must refer to a local directory");
  }
  return root;
}

/** A caller's own non-negative safe integer, refused before any native call. */
export function requiredNonNegativeInteger(value: unknown, field: string): number {
  if (!Number.isSafeInteger(value) || (value as number) < 0) {
    throw new Error(`Native response returned an invalid ${field}`);
  }
  return value as number;
}
