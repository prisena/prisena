import {
  FORMAT_PLUGIN_FORMAT_CATALOG,
  FORMAT_PLUGIN_FUNCTION_CATALOG,
} from "../../../src-tauri/resources/format-plugins/formatPluginStartup.generated";
import type { TargetKind } from "../../types";

/**
 * The one canonical Function catalog, generated from the Rust managed contract
 * (`prisena-format-plugin-assets`). Every compiled frontend module is
 * cross-checked against it; nothing here is learned from native bytes at
 * runtime.
 */
export type FormatFunctionId =
  (typeof FORMAT_PLUGIN_FUNCTION_CATALOG)[number]["functionId"];
export type ManagedFormatId =
  (typeof FORMAT_PLUGIN_FORMAT_CATALOG)[number]["formatId"];
export type ManagedFormatTargetKind =
  (typeof FORMAT_PLUGIN_FORMAT_CATALOG)[number]["targetKind"];
export type FormatBuildGroup =
  (typeof FORMAT_PLUGIN_FUNCTION_CATALOG)[number]["buildGroup"];

export type ParquetFunctionId = Extract<FormatFunctionId, `parquet.${string}`>;
export type OrcFunctionId = Extract<FormatFunctionId, `orc.${string}`>;
export type AvroFunctionId = Extract<FormatFunctionId, `avro.${string}`>;
export type CsvFunctionId = Extract<FormatFunctionId, `csv.${string}`>;
export type PaimonFunctionId = Extract<FormatFunctionId, `paimon.${string}`>;
export type IcebergFunctionId = Extract<FormatFunctionId, `iceberg.${string}`>;
export type DeltaFunctionId = Extract<FormatFunctionId, `delta.${string}`>;
export type HudiFunctionId = Extract<FormatFunctionId, `hudi.${string}`>;

/** Compile-time proof that every generated target kind is a known Workbench target. */
type AssertTrue<T extends true> = T;
type _ManagedTargetKindsAreTargetKinds = AssertTrue<
  ManagedFormatTargetKind extends TargetKind ? true : false
>;

export interface FormatCatalogEntry {
  readonly formatId: ManagedFormatId;
  readonly targetKind: ManagedFormatTargetKind;
  readonly recognitionFunctionId: FormatFunctionId;
  readonly frontendContractSha256: string;
}

export interface FormatFunctionCatalogEntry {
  readonly functionId: FormatFunctionId;
  readonly ownerFormatId: ManagedFormatId;
  readonly owner: ManagedFormatTargetKind;
  readonly requires: readonly FormatFunctionId[];
  readonly buildGroup: FormatBuildGroup;
}

export type FormatFunctionDependencyGraph = Readonly<
  Record<FormatFunctionId, readonly FormatFunctionId[]>
>;

export class FormatCatalogError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "FormatCatalogError";
    Object.freeze(this);
  }
}

const TARGET_KIND_BY_FORMAT: ReadonlyMap<string, ManagedFormatTargetKind> = new Map(
  FORMAT_PLUGIN_FORMAT_CATALOG.map((format) => [format.formatId, format.targetKind]),
);
const FORMAT_BY_TARGET_KIND: ReadonlyMap<string, ManagedFormatId> = new Map(
  FORMAT_PLUGIN_FORMAT_CATALOG.map((format) => [format.targetKind, format.formatId]),
);

export const MANAGED_FORMAT_CATALOG: readonly FormatCatalogEntry[] = Object.freeze(
  FORMAT_PLUGIN_FORMAT_CATALOG.map((format) => Object.freeze({
    formatId: format.formatId,
    targetKind: format.targetKind,
    recognitionFunctionId: format.recognitionFunctionId,
    frontendContractSha256: format.frontendContractSha256,
  })),
);

export const MANAGED_FORMAT_TARGET_KINDS: readonly ManagedFormatTargetKind[] =
  Object.freeze(MANAGED_FORMAT_CATALOG.map((format) => format.targetKind));

export const FORMAT_FUNCTION_CATALOG: ReadonlyMap<FormatFunctionId, FormatFunctionCatalogEntry> =
  new Map(FORMAT_PLUGIN_FUNCTION_CATALOG.map((entry) => [
    entry.functionId,
    Object.freeze({
      functionId: entry.functionId,
      ownerFormatId: entry.ownerFormatId,
      // A missing owner is a build defect surfaced by validateFormatCatalog;
      // the map itself must still construct so the failure page can render.
      owner: TARGET_KIND_BY_FORMAT.get(entry.ownerFormatId) ?? ("parquetFile" as ManagedFormatTargetKind),
      requires: Object.freeze([...entry.requires]) as readonly FormatFunctionId[],
      buildGroup: entry.buildGroup,
    }),
  ]));

export const ALL_FORMAT_FUNCTION_IDS: readonly FormatFunctionId[] = Object.freeze(
  FORMAT_PLUGIN_FUNCTION_CATALOG.map((entry) => entry.functionId),
);

export const FORMAT_FUNCTION_REQUIRES: FormatFunctionDependencyGraph = Object.freeze(
  Object.fromEntries(
    FORMAT_PLUGIN_FUNCTION_CATALOG.map((entry) => [
      entry.functionId,
      Object.freeze([...entry.requires]),
    ]),
  ) as Record<FormatFunctionId, readonly FormatFunctionId[]>,
);

const KNOWN_FUNCTION_IDS = new Set<string>(ALL_FORMAT_FUNCTION_IDS);
const KNOWN_FORMAT_IDS = new Set<string>(MANAGED_FORMAT_CATALOG.map((format) => format.formatId));
const KNOWN_TARGET_KINDS = new Set<string>(MANAGED_FORMAT_TARGET_KINDS);

export function isKnownFormatFunctionId(value: unknown): value is FormatFunctionId {
  return typeof value === "string" && KNOWN_FUNCTION_IDS.has(value);
}

export function isManagedFormatId(value: unknown): value is ManagedFormatId {
  return typeof value === "string" && KNOWN_FORMAT_IDS.has(value);
}

export function isManagedFormatTargetKind(value: unknown): value is ManagedFormatTargetKind {
  return typeof value === "string" && KNOWN_TARGET_KINDS.has(value);
}

export function targetKindForFormatId(formatId: ManagedFormatId): ManagedFormatTargetKind {
  const targetKind = TARGET_KIND_BY_FORMAT.get(formatId);
  if (targetKind === undefined) {
    throw new FormatCatalogError(`Managed format ${formatId} has no target kind`);
  }
  return targetKind;
}

export function formatIdForTargetKind(targetKind: ManagedFormatTargetKind): ManagedFormatId {
  const formatId = FORMAT_BY_TARGET_KIND.get(targetKind);
  if (formatId === undefined) {
    throw new FormatCatalogError(`Target kind ${targetKind} has no managed format`);
  }
  return formatId;
}

export function formatFunctionCatalogEntry(
  functionId: FormatFunctionId,
): FormatFunctionCatalogEntry {
  const entry = FORMAT_FUNCTION_CATALOG.get(functionId);
  if (entry === undefined) {
    throw new FormatCatalogError(`Unknown format function ${String(functionId)}`);
  }
  return entry;
}

/** The Functions one semantic frontend owner must declare, in catalog order. */
export function catalogFunctionIdsForFormat(formatId: ManagedFormatId): readonly FormatFunctionId[] {
  return ALL_FORMAT_FUNCTION_IDS.filter(
    (functionId) => FORMAT_FUNCTION_CATALOG.get(functionId)?.ownerFormatId === formatId,
  );
}

/**
 * Validate the prerequisite graph before any registry or directory admission.
 * Public so an explicit graph (tests, a future regenerated catalog) passes the
 * same guard as the generated one.
 */
export function validateFormatFunctionDependencyGraph(
  graph: FormatFunctionDependencyGraph,
): void {
  if (typeof graph !== "object" || graph === null) {
    throw new FormatCatalogError("Format function dependency graph is not an object");
  }
  const raw = graph as Readonly<Record<string, unknown>>;
  for (const key of Object.keys(raw)) {
    if (!isKnownFormatFunctionId(key)) {
      throw new FormatCatalogError(`Dependency graph defines unknown function ${key}`);
    }
  }
  for (const id of ALL_FORMAT_FUNCTION_IDS) {
    const dependencies = raw[id];
    if (!Array.isArray(dependencies)) {
      throw new FormatCatalogError(`Dependency graph has no list for ${id}`);
    }
    for (const dependency of dependencies) {
      if (!isKnownFormatFunctionId(dependency)) {
        throw new FormatCatalogError(`${id} requires unknown function ${String(dependency)}`);
      }
    }
  }
  const visiting = new Set<FormatFunctionId>();
  const visited = new Set<FormatFunctionId>();
  const path: FormatFunctionId[] = [];
  const visit = (id: FormatFunctionId): void => {
    if (visited.has(id)) return;
    if (visiting.has(id)) {
      const cycle = [...path.slice(path.indexOf(id)), id];
      throw new FormatCatalogError(
        `Format function dependency cycle: ${cycle.join(" -> ")}`,
      );
    }
    visiting.add(id);
    path.push(id);
    for (const dependency of graph[id]) visit(dependency);
    path.pop();
    visiting.delete(id);
    visited.add(id);
  };
  for (const id of ALL_FORMAT_FUNCTION_IDS) visit(id);
}

/**
 * Prove the generated catalog is a closed, well-formed declaration: eight
 * distinct formats and target kinds, every Function owned by a listed format
 * with a query and recognition Function, and an acyclic prerequisite graph
 * that never crosses format owners.
 */
export function validateFormatCatalog(): void {
  const seenFormats = new Set<string>();
  const seenTargets = new Set<string>();
  for (const format of MANAGED_FORMAT_CATALOG) {
    if (seenFormats.has(format.formatId)) {
      throw new FormatCatalogError(`Generated catalog repeats format ${format.formatId}`);
    }
    if (seenTargets.has(format.targetKind)) {
      throw new FormatCatalogError(`Generated catalog repeats target kind ${format.targetKind}`);
    }
    seenFormats.add(format.formatId);
    seenTargets.add(format.targetKind);
    if (!/^[0-9a-f]{64}$/.test(format.frontendContractSha256)) {
      throw new FormatCatalogError(`Format ${format.formatId} has an invalid frontend contract digest`);
    }
    const recognition = FORMAT_FUNCTION_CATALOG.get(format.recognitionFunctionId);
    if (recognition?.ownerFormatId !== format.formatId || recognition.requires.length !== 0) {
      throw new FormatCatalogError(`Format ${format.formatId} has no owned recognition function`);
    }
    const query = FORMAT_FUNCTION_CATALOG.get(`${format.formatId}.query` as FormatFunctionId);
    if (query?.ownerFormatId !== format.formatId || query.buildGroup !== "query") {
      throw new FormatCatalogError(`Format ${format.formatId} has no owned query function`);
    }
  }
  if (MANAGED_FORMAT_CATALOG.length !== 8) {
    throw new FormatCatalogError("Generated catalog must declare exactly eight formats");
  }
  const seenFunctions = new Set<string>();
  for (const entry of FORMAT_PLUGIN_FUNCTION_CATALOG) {
    if (seenFunctions.has(entry.functionId)) {
      throw new FormatCatalogError(`Generated catalog repeats function ${entry.functionId}`);
    }
    seenFunctions.add(entry.functionId);
    if (!KNOWN_FORMAT_IDS.has(entry.ownerFormatId)) {
      throw new FormatCatalogError(`Function ${entry.functionId} names unknown owner ${entry.ownerFormatId}`);
    }
    if (!entry.functionId.startsWith(`${entry.ownerFormatId}.`)) {
      throw new FormatCatalogError(`Function ${entry.functionId} is misowned by ${entry.ownerFormatId}`);
    }
    for (const required of entry.requires) {
      const dependency = FORMAT_FUNCTION_CATALOG.get(required);
      if (dependency === undefined) {
        throw new FormatCatalogError(`Function ${entry.functionId} requires unknown ${required}`);
      }
      if (dependency.ownerFormatId !== entry.ownerFormatId) {
        throw new FormatCatalogError(`Function ${entry.functionId} requires another format's ${required}`);
      }
    }
  }
  validateFormatFunctionDependencyGraph(FORMAT_FUNCTION_REQUIRES);
}

/** Every prerequisite of a Function, transitively, excluding itself. */
export function formatFunctionClosure(functionId: FormatFunctionId): readonly FormatFunctionId[] {
  const closure = new Set<FormatFunctionId>();
  const visit = (id: FormatFunctionId): void => {
    for (const required of FORMAT_FUNCTION_REQUIRES[id] ?? []) {
      if (closure.has(required)) continue;
      closure.add(required);
      visit(required);
    }
  };
  visit(functionId);
  return [...closure];
}
