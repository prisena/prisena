import type {
  GenerationDirectory, GenerationFormat, GenerationFormatOptions, GenerationPhase, GenerationRequest,
  GenerationScaleFactor, GenerationSnapshot, GenerationTable, WorkspaceRoot,
} from "../types";
import { createDefaultGenerationFormatOptions, resolveGenerationFormatOptions, sameGenerationFormatOptions } from "./formatOptions";
import {
  BUILD_GENERATE_AVRO, BUILD_GENERATE_CSV, BUILD_GENERATE_DELTA,
  BUILD_GENERATE_ICEBERG, BUILD_GENERATE_PAIMON, BUILD_GENERATE_PARQUET,
} from "../buildSelection";

export const GENERATION_TABLES = ["region", "nation", "supplier", "customer", "part", "partsupp", "orders", "lineitem"] as const satisfies readonly GenerationTable[];
export const GENERATION_FORMATS = [
  ...(BUILD_GENERATE_PARQUET ? ["parquet" as const] : []),
  ...(BUILD_GENERATE_AVRO ? ["avro" as const] : []),
  ...(BUILD_GENERATE_CSV ? ["csv" as const] : []),
  ...(BUILD_GENERATE_PAIMON ? ["paimon" as const] : []),
  ...(BUILD_GENERATE_ICEBERG ? ["iceberg" as const] : []),
  ...(BUILD_GENERATE_DELTA ? ["delta" as const] : []),
] as const satisfies readonly GenerationFormat[];
export const GENERATION_SCALES = ["0.001", "0.01", "0.1", "1"] as const satisfies readonly GenerationScaleFactor[];
export const GENERATION_TARGET_KINDS = {
  parquet: "parquetFile", avro: "avroFile", csv: "csvFile",
  paimon: "paimonTable", iceberg: "icebergTable", delta: "deltaTable",
} as const;

export interface GenerationDraft {
  scaleFactor: GenerationScaleFactor;
  tables: GenerationTable[];
  format: GenerationFormat;
  destinationKind: "workspace" | "selected";
  selectedDirectory: GenerationDirectory | null;
  directoryName: string;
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
    scaleFactor: "0.01", tables: [...GENERATION_TABLES], format: GENERATION_FORMATS[0] ?? "parquet",
    destinationKind: "workspace", selectedDirectory: null,
    directoryName: generationDirectoryName("0.01", now),
    formatOptions: createDefaultGenerationFormatOptions(), optionNumberInputs: {},
  };
}

export function isValidGenerationDirectoryName(name: string): boolean {
  return /^[A-Za-z0-9][A-Za-z0-9._-]{0,79}$/.test(name);
}

export function generationRequest(draft: GenerationDraft, root: WorkspaceRoot | null): GenerationRequest | null {
  if (!GENERATION_FORMATS.includes(draft.format) || !isValidGenerationDirectoryName(draft.directoryName) || draft.tables.length === 0) return null;
  const resolved = resolveGenerationFormatOptions(draft.formatOptions, draft.optionNumberInputs, [draft.format]);
  if (resolved.problems.length > 0) return null;
  const destination = draft.destinationKind === "workspace"
    ? root?.kind === "localDirectory" ? { kind: "workspace" as const, rootId: root.rootId } : null
    : draft.selectedDirectory ? { kind: "selected" as const, directoryId: draft.selectedDirectory.directoryId } : null;
  return destination ? {
    destination, directoryName: draft.directoryName, scaleFactor: draft.scaleFactor,
    tables: [...draft.tables], formats: [draft.format],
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
    || previous.tables.join() !== next.tables.join() || previous.formats.join() !== next.formats.join()
    || !sameGenerationFormatOptions(previous.formatOptions, next.formatOptions)) return false;
  const phaseOrder = { preparing: 0, generating: 1, finalizing: 2, canceling: 3, completed: 4, canceled: 4, failed: 4 };
  if (phaseOrder[next.phase] < phaseOrder[previous.phase] || next.completedOutputs < previous.completedOutputs) return false;
  return !generationIsActive(next.phase) || previous.currentTable !== next.currentTable || previous.currentFormat !== next.currentFormat
    || next.rowsWritten >= previous.rowsWritten;
}

export function toggleGenerationSelection<T extends string>(selection: T[], item: T, order: readonly T[]): T[] {
  const selected = new Set(selection);
  if (selected.has(item)) selected.delete(item); else selected.add(item);
  return order.filter((candidate) => selected.has(candidate));
}
