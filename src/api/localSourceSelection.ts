/** Generic native entry policy; no source path or table revision is inferred here. */
import type { LocalPickKind, WorkerPluginDescriptionV1, WorkspaceSourceSelection } from "../generated/wire/types";
import type { WorkspaceEntry } from "../types";

export interface LocalSourceOpenPolicy {
  readonly targetShape: WorkerPluginDescriptionV1["targetShape"];
  readonly picker: LocalPickKind;
}

export function workspaceSourcePlan(rootId: string, entry: WorkspaceEntry, policy: LocalSourceOpenPolicy):
  | { readonly kind: "metadataPicker" }
  | { readonly kind: "direct"; readonly mayFocus: boolean; readonly selection: WorkspaceSourceSelection } {
  if (entry.structuralKind === "file" && policy.targetShape === "file" && policy.picker === "file") {
    return { kind: "direct", mayFocus: true, selection: { kind: "standaloneFile", rootId, entryId: entry.entryId } };
  }
  if (entry.structuralKind !== "directory" || policy.targetShape !== "directory") {
    throw new Error("The Workspace entry does not match the selected target shape");
  }
  if (policy.picker === "tableWithMetadata") return { kind: "metadataPicker" };
  if (policy.picker !== "directory") throw new Error("The directory target has no directory entry action");
  // Discovery identity proves no format-native table Version or Snapshot.
  return { kind: "direct", mayFocus: false, selection: { kind: "tableRoot", rootId, entryId: entry.entryId } };
}
