import type {
  GenerationDirectory, GenerationFormat, GenerationFormatOptions, GenerationPhase, GenerationRequest,
  GenerationScaleFactor, GenerationSnapshot, GenerationTable, TargetKind, WorkspaceRoot,
} from "../types";
import { createDefaultGenerationFormatOptions, resolveGenerationFormatOptions, sameGenerationFormatOptions } from "./formatOptions";
import { BUNDLED_GENERATION_FORMATS } from "../formats/generator/registry";
import { targetKindOfFormat } from "../formats/frontend/catalog";

export const GENERATION_TABLES = ["region", "nation", "supplier", "customer", "part", "partsupp", "orders", "lineitem"] as const satisfies readonly GenerationTable[];
/** The formats with a selected Generator contribution; empty when Generate is not built. */
export const GENERATION_FORMATS: readonly GenerationFormat[] = BUNDLED_GENERATION_FORMATS;
export const GENERATION_SCALES = ["0.001", "0.01", "0.1", "1"] as const satisfies readonly GenerationScaleFactor[];

/** The target a Generate format's outputs open as: its plugin manifest's target kind. */
export function generationTargetKind(format: GenerationFormat): TargetKind | undefined {
  return targetKindOfFormat(format);
}

export interface GenerationDraft {
  scaleFactor: GenerationScaleFactor;
  tables: GenerationTable[];
  /** Null only in a build without a selected Generator contribution. */
  format: GenerationFormat | null;
  destinationKind: "workspace" | "selected";
  selectedDirectory: GenerationDirectory | null;
  directoryName: string;
  directoryNameMode: "automatic" | "custom";
  formatOptions: GenerationFormatOptions;
  /** Raw numbers stay editable even when empty or outside an admitted range. */
  optionNumberInputs: Record<string, string>;
}

export function generationDirectoryName(scale: GenerationScaleFactor, now = new Date()): string {
  const stamp = now.toISOString().replace(/[-:]/g, "").replace("T", "-").slice(0, 15);
  return `tpch-${scale}-${stamp}`;
}

export function createGenerationDraft(now?: Date): GenerationDraft {
  return {
    scaleFactor: "0.01", tables: [...GENERATION_TABLES], format: GENERATION_FORMATS[0] ?? null,
    destinationKind: "workspace", selectedDirectory: null,
    directoryName: generationDirectoryName("0.01", now),
    directoryNameMode: "automatic",
    formatOptions: createDefaultGenerationFormatOptions(), optionNumberInputs: {},
  };
}

export type GenerationDraftChange =
  | { type: "scale"; scaleFactor: GenerationScaleFactor }
  | { type: "directoryName"; directoryName: string }
  | { type: "newBatch"; now: Date };

/** Draft-only edits; accepted generation snapshots keep their frozen name. */
export function transitionGenerationDraft(draft: GenerationDraft, change: GenerationDraftChange): GenerationDraft {
  switch (change.type) {
    case "scale": return {
      ...draft, scaleFactor: change.scaleFactor,
      directoryName: draft.directoryNameMode === "automatic"
        ? `tpch-${change.scaleFactor}-${draft.directoryName.slice(`tpch-${draft.scaleFactor}-`.length)}`
        : draft.directoryName,
    };
    case "directoryName": return { ...draft, directoryName: change.directoryName, directoryNameMode: "custom" };
    case "newBatch": return { ...draft, directoryName: generationDirectoryName(draft.scaleFactor, change.now), directoryNameMode: "automatic" };
  }
}

export function isValidGenerationDirectoryName(name: string): boolean {
  return /^[A-Za-z0-9][A-Za-z0-9._-]{0,79}$/.test(name);
}

export function generationRequest(draft: GenerationDraft, root: WorkspaceRoot | null): GenerationRequest | null {
  const format = draft.format;
  if (format === null || !GENERATION_FORMATS.includes(format) || !isValidGenerationDirectoryName(draft.directoryName) || draft.tables.length === 0) return null;
  const resolved = resolveGenerationFormatOptions(draft.formatOptions, draft.optionNumberInputs, [format]);
  if (resolved.problems.length > 0) return null;
  const destination = draft.destinationKind === "workspace"
    ? root?.kind === "localDirectory" ? { kind: "workspace" as const, rootId: root.rootId } : null
    : draft.selectedDirectory ? { kind: "selected" as const, directoryId: draft.selectedDirectory.directoryId } : null;
  return destination ? {
    destination, directoryName: draft.directoryName, scaleFactor: draft.scaleFactor,
    tables: [...draft.tables], formats: [format],
    formatOptions: resolved.options,
  } : null;
}

export function generationIsActive(phase: GenerationPhase): boolean {
  return phase === "preparing" || phase === "generating" || phase === "finalizing" || phase === "canceling";
}

/** A poll started before cancellation or publication cannot regress retained progress. */
export function acceptGenerationSnapshot(previous: GenerationSnapshot | null, next: GenerationSnapshot): boolean {
  if (!previous) return true;
  if (previous.jobId !== next.jobId || !generationIsActive(previous.phase)) return false;
  if (previous.scaleFactor !== next.scaleFactor || previous.directoryName !== next.directoryName
    || previous.destinationDisplayPath !== next.destinationDisplayPath
    || previous.plugin?.pluginId !== next.plugin?.pluginId
    || previous.plugin?.workerGroupId !== next.plugin?.workerGroupId
    || previous.tables.join() !== next.tables.join() || previous.formats.join() !== next.formats.join()
    || !sameGenerationFormatOptions(previous.formatOptions, next.formatOptions)) return false;
  const phaseOrder = { preparing: 0, generating: 1, finalizing: 2, canceling: 3, completed: 4, canceled: 4, failed: 4 };
  if (phaseOrder[next.phase] < phaseOrder[previous.phase]) return false;
  // The batch's own end is never refused: the monitor stops at the first
  // terminal phase it reads, so a terminal snapshot dropped here would leave
  // the Window in its last active phase for good (#532). Only an active
  // snapshot can be a stale read that regresses retained progress.
  if (!generationIsActive(next.phase)) return true;
  if (next.completedOutputs < previous.completedOutputs) return false;
  return previous.currentTable !== next.currentTable || previous.currentFormat !== next.currentFormat
    || next.rowsWritten >= previous.rowsWritten;
}

export function toggleGenerationSelection<T extends string>(selection: T[], item: T, order: readonly T[]): T[] {
  const selected = new Set(selection);
  if (selected.has(item)) selected.delete(item); else selected.add(item);
  return order.filter((candidate) => selected.has(candidate));
}
