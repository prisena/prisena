import type { GeneratedOutput, GenerationDirectory, GenerationFailure, GenerationRequest, GenerationSnapshot } from "../types";
import { GENERATION_FORMATS, GENERATION_SCALES, GENERATION_TABLES, generationTargetKind, isValidGenerationDirectoryName } from "../generator/generationModel";
import { decodeGenerationFormatOptions } from "./generatorOptionsDecode";

const phases = ["preparing", "generating", "finalizing", "completed", "canceling", "canceled", "failed"] as const;
const errorCodes = ["invalidRequest", "busy", "directoryUnavailable", "destinationChanged", "nameConflict", "runtimeUnavailable", "writeFailed", "canceled", "cleanupFailed", "notFound"] as const;

function object(value: unknown, keys: readonly string[], label: string): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) throw new Error(`Invalid ${label}`);
  const raw = value as Record<string, unknown>;
  if (Object.keys(raw).length !== keys.length || keys.some((key) => !Object.hasOwn(raw, key))) throw new Error(`Invalid ${label} fields`);
  return raw;
}
function text(value: unknown, label: string, maximum = 4096): string {
  if (typeof value !== "string" || value.length === 0 || value.length > maximum || value.includes("\0")) throw new Error(`Invalid ${label}`);
  return value;
}
function integer(value: unknown, label: string, maximum = Number.MAX_SAFE_INTEGER): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0 || value > maximum) throw new Error(`Invalid ${label}`);
  return value;
}
function member<T extends string>(value: unknown, options: readonly T[], label: string): T {
  if (typeof value !== "string" || !options.includes(value as T)) throw new Error(`Invalid ${label}`);
  return value as T;
}
function selection<T extends string>(value: unknown, options: readonly T[], label: string): T[] {
  if (!Array.isArray(value) || value.length === 0 || value.length > options.length) throw new Error(`Invalid ${label}`);
  const values = value.map((item) => member(item, options, label));
  if (new Set(values).size !== values.length) throw new Error(`Duplicate ${label}`);
  return values;
}

export function decodeGenerationDirectory(value: unknown): GenerationDirectory | null {
  if (value === null) return null;
  const raw = object(value, ["directoryId", "displayPath"], "generation directory");
  return { directoryId: text(raw.directoryId, "directory ID", 256), displayPath: text(raw.displayPath, "directory path") };
}

export function decodeGenerationFailure(value: unknown): GenerationFailure {
  const raw = object(value, ["code", "message"], "generation failure");
  return { code: member(raw.code, errorCodes, "generation error code"), message: text(raw.message, "generation error message") };
}

export function validateGenerationRequest(value: unknown): GenerationRequest {
  const raw = object(value, ["destination", "directoryName", "scaleFactor", "tables", "formats", "formatOptions"], "generation request");
  if (!raw.destination || typeof raw.destination !== "object") throw new Error("Invalid generation destination");
  const kind = member((raw.destination as Record<string, unknown>).kind, ["workspace", "selected"] as const, "destination kind");
  const destination = object(raw.destination, kind === "workspace" ? ["kind", "rootId"] : ["kind", "directoryId"], "generation destination");
  const directoryName = text(raw.directoryName, "directory name", 80);
  if (!isValidGenerationDirectoryName(directoryName)) throw new Error("Invalid generation directory name");
  return {
    destination: kind === "workspace"
      ? { kind, rootId: text(destination.rootId, "Root ID", 256) }
      : { kind, directoryId: text(destination.directoryId, "directory ID", 256) },
    directoryName, scaleFactor: member(raw.scaleFactor, GENERATION_SCALES, "scale factor"),
    tables: selection(raw.tables, GENERATION_TABLES, "tables"), formats: selection(raw.formats, GENERATION_FORMATS, "formats"),
    formatOptions: decodeGenerationFormatOptions(raw.formatOptions),
  };
}

export function decodeGenerationSnapshot(value: unknown): GenerationSnapshot | null {
  if (value === null) return null;
  const fields = ["jobId", "phase", "scaleFactor", "tables", "formats", "formatOptions", "directoryName", "destinationDisplayPath", "currentTable", "currentFormat", "rowsWritten", "completedOutputs", "totalOutputs", "outputs", "error"];
  const hasPlugin = typeof value === "object" && value !== null && Object.hasOwn(value, "plugin");
  const raw = object(value, hasPlugin ? [...fields, "plugin"] : fields, "generation snapshot");
  const phase = member(raw.phase, phases, "generation phase");
  const tables = selection(raw.tables, GENERATION_TABLES, "tables");
  const formats = selection(raw.formats, GENERATION_FORMATS, "formats");
  let plugin: GenerationSnapshot["plugin"];
  if (hasPlugin) {
    const binding = object(raw.plugin, ["pluginId", "workerGroupId"], "generation plugin");
    const pluginId = text(binding.pluginId, "generation plugin ID", 64);
    const workerGroupId = text(binding.workerGroupId, "generation worker group", 96);
    if (!/^[a-z][a-z0-9-]{0,63}$/.test(pluginId)
      || !/^[A-Za-z0-9][A-Za-z0-9._:-]{0,95}$/.test(workerGroupId)
      || formats.length !== 1) throw new Error("Invalid generation plugin binding");
    plugin = { pluginId, workerGroupId };
  }
  const totalOutputs = integer(raw.totalOutputs, "total outputs", 64);
  const completedOutputs = integer(raw.completedOutputs, "completed outputs", totalOutputs);
  if (totalOutputs !== tables.length * formats.length) throw new Error("Generation output total disagrees with selections");
  if (!Array.isArray(raw.outputs) || raw.outputs.length > 64) throw new Error("Invalid generation outputs");
  if (phase === "completed" ? raw.outputs.length !== totalOutputs || completedOutputs !== totalOutputs : raw.outputs.length !== 0) throw new Error("Generation publication is incomplete");
  const outputs: GeneratedOutput[] = raw.outputs.map((value) => {
    const item = object(value, ["outputId", "table", "format", "rowCount", "bytes", "displayPath", "targetKind"], "generated output");
    const table = member(item.table, tables, "output table");
    const format = member(item.format, formats, "output format");
    const targetKind = generationTargetKind(format);
    if (targetKind === undefined || item.targetKind !== targetKind) throw new Error("Generated output kind disagrees with format");
    return { outputId: text(item.outputId, "output ID", 256), table, format, rowCount: integer(item.rowCount, "output rows"), bytes: integer(item.bytes, "output bytes"), displayPath: text(item.displayPath, "output path"), targetKind };
  });
  if (new Set(outputs.map((item) => item.outputId)).size !== outputs.length
    || new Set(outputs.map((item) => `${item.table}/${item.format}`)).size !== outputs.length) throw new Error("Duplicate generated outputs");
  const currentTable = raw.currentTable === null ? null : member(raw.currentTable, tables, "current table");
  const currentFormat = raw.currentFormat === null ? null : member(raw.currentFormat, formats, "current format");
  if ((currentTable === null) !== (currentFormat === null)) throw new Error("Incomplete current output identity");
  const error = raw.error === null ? null : decodeGenerationFailure(raw.error);
  if (phase === "failed" && error === null) throw new Error("Missing generation failure");
  if (error !== null && phase !== "failed" && phase !== "canceled") throw new Error("Unexpected generation failure");
  return {
    jobId: text(raw.jobId, "generation job ID", 256), phase, tables, formats,
    ...(plugin ? { plugin } : {}),
    formatOptions: decodeGenerationFormatOptions(raw.formatOptions),
    scaleFactor: member(raw.scaleFactor, GENERATION_SCALES, "scale factor"),
    directoryName: text(raw.directoryName, "directory name", 80), destinationDisplayPath: text(raw.destinationDisplayPath, "destination path"),
    currentTable, currentFormat, rowsWritten: integer(raw.rowsWritten, "rows written"), completedOutputs, totalOutputs, outputs, error,
  };
}

export function requireGenerationSnapshot(value: unknown): GenerationSnapshot {
  const snapshot = decodeGenerationSnapshot(value);
  if (!snapshot) throw new Error("Missing generation snapshot");
  return snapshot;
}
