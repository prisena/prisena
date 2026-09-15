import { dispatchFormatOperation } from "../../api/formatOperation";
import { PAIMON_FUNCTION_IDS, paimonFrontendModule } from "./paimon";
import { PARQUET_FUNCTION_IDS, parquetFrontendModule } from "./parquet";
import {
  FormatFrontendError,
  freezeRouteProjection,
  projectFormatNativeAction,
  type AdmittedFormatFunctions,
  type FormatFrontendModule,
  type FormatFrontendRouteProjection,
  type FormatFunctionDecision,
  type FormatFunctionId,
  type FormatFunctionSelection,
  type FormatFunctionSnapshot,
  type ManagedFormatTargetKind,
  type ProjectedFormatFunction,
} from "./types";

export const ALL_FORMAT_FUNCTION_IDS = Object.freeze([
  ...PARQUET_FUNCTION_IDS,
  ...PAIMON_FUNCTION_IDS,
] satisfies readonly FormatFunctionId[]);

export const BUNDLED_FORMAT_FRONTEND_MODULES = Object.freeze([
  parquetFrontendModule,
  paimonFrontendModule,
] satisfies readonly FormatFrontendModule[]);

const EXPECTED_OWNER: ReadonlyMap<FormatFunctionId, ManagedFormatTargetKind> = new Map([
  ...PARQUET_FUNCTION_IDS.map((id) => [id, "parquetFile"] as const),
  ...PAIMON_FUNCTION_IDS.map((id) => [id, "paimonTable"] as const),
]);
const KNOWN_IDS = new Set<string>(ALL_FORMAT_FUNCTION_IDS);
const KNOWN_DECISIONS = new Set<string>(["available", "notSelected"]);
const EXPECTED_QUERY_FUNCTION = Object.freeze({
  parquetFile: "parquet.query",
  paimonTable: "paimon.query",
} satisfies Record<ManagedFormatTargetKind, FormatFunctionId>);

function requires(...ids: FormatFunctionId[]): readonly FormatFunctionId[] {
  return Object.freeze(ids);
}

const FORMAT_FUNCTION_REQUIRES = Object.freeze({
  "parquet.recognize": requires(),
  "parquet.open": requires("parquet.recognize"),
  "parquet.schema": requires("parquet.open"),
  "parquet.row-groups": requires("parquet.open"),
  "parquet.column-chunks": requires("parquet.row-groups"),
  "parquet.pages": requires("parquet.column-chunks"),
  "parquet.quick-look": requires("parquet.open"),
  "parquet.preview": requires("parquet.open"),
  "parquet.page-introspect": requires("parquet.pages"),
  "parquet.query": requires("parquet.open"),
  "parquet.generate": requires(),
  "paimon.recognize": requires(),
  "paimon.open": requires("paimon.recognize"),
  "paimon.snapshot": requires("paimon.open"),
  "paimon.schema": requires("paimon.open"),
  "paimon.manifests": requires("paimon.open"),
  "paimon.membership": requires("paimon.open"),
  "paimon.layout": requires("paimon.open"),
  "paimon.changelog": requires("paimon.open"),
  "paimon.indexes": requires("paimon.open"),
  "paimon.quick-look": requires("paimon.open"),
  "paimon.logical-preview": requires("paimon.open"),
  "paimon.query": requires("paimon.open"),
  "paimon.generate": requires(),
  "paimon.child.parquet.structure": requires("paimon.membership"),
  "paimon.child.parquet.preview": requires("paimon.child.parquet.structure"),
  "paimon.child.parquet.page-introspect": requires("paimon.child.parquet.structure"),
  "paimon.child.orc.structure": requires("paimon.membership"),
  "paimon.child.orc.preview": requires("paimon.child.orc.structure"),
  "paimon.child.orc.stream-introspect": requires("paimon.child.orc.structure"),
  "paimon.child.avro.structure": requires("paimon.membership"),
  "paimon.child.avro.preview": requires("paimon.child.avro.structure"),
  "paimon.child.avro.block-detail": requires("paimon.child.avro.structure"),
} satisfies Record<FormatFunctionId, readonly FormatFunctionId[]>);

export type FormatFunctionDependencyGraph = Readonly<
  Record<FormatFunctionId, readonly FormatFunctionId[]>
>;

class FrozenReadonlyMap<K, V> implements ReadonlyMap<K, V> {
  readonly #values: Map<K, V>;

  constructor(values: Iterable<readonly [K, V]>) {
    this.#values = new Map(values);
    Object.freeze(this);
  }

  get size(): number { return this.#values.size; }
  get(key: K): V | undefined { return this.#values.get(key); }
  has(key: K): boolean { return this.#values.has(key); }
  entries(): MapIterator<[K, V]> { return this.#values.entries(); }
  keys(): MapIterator<K> { return this.#values.keys(); }
  values(): MapIterator<V> { return this.#values.values(); }
  [Symbol.iterator](): MapIterator<[K, V]> { return this.#values[Symbol.iterator](); }
  forEach(
    callbackfn: (value: V, key: K, map: ReadonlyMap<K, V>) => void,
    thisArg?: unknown,
  ): void {
    for (const [key, value] of this.#values) callbackfn.call(thisArg, value, key, this);
  }
}

function objectRecord(value: unknown): Readonly<Record<string, unknown>> | null {
  return typeof value === "object" && value !== null
    ? value as Readonly<Record<string, unknown>>
    : null;
}

function isKnownFunction(id: string): id is FormatFunctionId {
  return KNOWN_IDS.has(id);
}

function isKnownDecision(value: unknown): value is FormatFunctionDecision {
  return typeof value === "string" && KNOWN_DECISIONS.has(value);
}

/**
 * Validate the catalog graph before applying a startup selection. Kept public so
 * the same guard can admit a generated catalog when #249 supplies one.
 */
export function validateFormatFunctionDependencyGraph(
  graph: FormatFunctionDependencyGraph,
): void {
  const raw = objectRecord(graph);
  if (raw === null) {
    throw new FormatFrontendError(
      "unknownFunctionDependency",
      "Format function dependency graph is not an object",
    );
  }
  for (const key of Object.keys(raw)) {
    if (!isKnownFunction(key)) {
      throw new FormatFrontendError(
        "unknownFunctionDependency",
        `Dependency graph defines unknown function ${key}`,
      );
    }
  }
  for (const id of ALL_FORMAT_FUNCTION_IDS) {
    const dependencies = raw[id];
    if (!Array.isArray(dependencies)) {
      throw new FormatFrontendError(
        "unknownFunctionDependency",
        `Dependency graph has no list for ${id}`,
      );
    }
    for (const dependency of dependencies) {
      if (typeof dependency !== "string" || !isKnownFunction(dependency)) {
        throw new FormatFrontendError(
          "unknownFunctionDependency",
          `${id} requires unknown function ${String(dependency)}`,
        );
      }
    }
  }

  const visiting = new Set<FormatFunctionId>();
  const visited = new Set<FormatFunctionId>();
  const path: FormatFunctionId[] = [];
  const visit = (id: FormatFunctionId): void => {
    if (visited.has(id)) return;
    if (visiting.has(id)) {
      const cycleStart = path.indexOf(id);
      const cycle = [...path.slice(cycleStart), id];
      throw new FormatFrontendError(
        "functionDependencyCycle",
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

function validateAvailableClosure(
  snapshot: ReadonlyMap<FormatFunctionId, FormatFunctionSnapshot>,
  graph: FormatFunctionDependencyGraph,
): void {
  for (const [id, value] of snapshot) {
    if (value.decision !== "available") continue;
    for (const required of graph[id]) {
      const dependency = snapshot.get(required);
      if (dependency?.decision !== "available") {
        throw new FormatFrontendError(
          "incompleteFunctionClosure",
          `Available function ${id} requires available ${required}, got ${dependency?.decision ?? "missing"}`,
        );
      }
    }
  }
}

function canonicalProjectedFunction(
  value: unknown,
  module: FormatFrontendModule,
  snapshot: ReadonlyMap<FormatFunctionId, FormatFunctionSnapshot>,
): ProjectedFormatFunction {
  const projected = objectRecord(value);
  if (projected === null
    || typeof projected.functionId !== "string"
    || !isKnownFunction(projected.functionId)) {
    throw new FormatFrontendError(
      "invalidProjection",
      `${module.descriptor.targetKind} returned an invalid required function`,
    );
  }
  if (!module.descriptor.functionIds.includes(projected.functionId)) {
    throw new FormatFrontendError(
      "undeclaredProjectedFunction",
      `${module.descriptor.targetKind} projected undeclared function ${projected.functionId}`,
    );
  }
  const frozen = snapshot.get(projected.functionId);
  if (!isKnownDecision(projected.decision) || frozen?.decision !== projected.decision) {
    throw new FormatFrontendError(
      "projectionDecisionMismatch",
      `${module.descriptor.targetKind} projected a stale decision for ${projected.functionId}`,
    );
  }
  return Object.freeze({
    functionId: projected.functionId,
    decision: projected.decision,
  });
}

function canonicalProjection(
  value: unknown,
  module: FormatFrontendModule,
  snapshot: ReadonlyMap<FormatFunctionId, FormatFunctionSnapshot>,
): FormatFrontendRouteProjection {
  const projection = objectRecord(value);
  if (projection === null) {
    throw new FormatFrontendError(
      "invalidProjection",
      `${module.descriptor.targetKind} returned a non-object projection`,
    );
  }
  if (projection.targetKind !== module.descriptor.targetKind) {
    throw new FormatFrontendError(
      "projectionTargetMismatch",
      `${module.descriptor.targetKind} projected target ${String(projection.targetKind)}`,
    );
  }
  return freezeRouteProjection(
    module.descriptor.targetKind,
    canonicalProjectedFunction(projection.required, module, snapshot),
  );
}

function validateModules(
  modules: readonly FormatFrontendModule[],
): Map<ManagedFormatTargetKind, FormatFrontendModule> {
  if (!Array.isArray(modules)) {
    throw new FormatFrontendError("invalidModule", "Frontend modules must be an array");
  }
  const byTarget = new Map<ManagedFormatTargetKind, FormatFrontendModule>();
  const functionOwners = new Map<FormatFunctionId, ManagedFormatTargetKind>();
  for (const rawModule of modules as readonly unknown[]) {
    const moduleValue = objectRecord(rawModule);
    const descriptorValue = objectRecord(moduleValue?.descriptor);
    if (moduleValue === null
      || descriptorValue === null
      || (descriptorValue.targetKind !== "parquetFile"
        && descriptorValue.targetKind !== "paimonTable")
      || !Array.isArray(descriptorValue.functionIds)
      || typeof moduleValue.projectRoute !== "function") {
      throw new FormatFrontendError("invalidModule", "Invalid format frontend module");
    }
    const targetKind = descriptorValue.targetKind;
    if (byTarget.has(targetKind)) {
      throw new FormatFrontendError(
        "duplicateTargetKind",
        `Duplicate frontend module for ${targetKind}`,
      );
    }
    const functionIds: FormatFunctionId[] = [];
    const ownedHere = new Set<FormatFunctionId>();
    for (const candidate of descriptorValue.functionIds) {
      if (typeof candidate !== "string" || !isKnownFunction(candidate)) {
        throw new FormatFrontendError(
          "unknownFunction",
          `Frontend module owns unknown function ${String(candidate)}`,
        );
      }
      if (ownedHere.has(candidate) || functionOwners.has(candidate)) {
        throw new FormatFrontendError(
          "duplicateFunctionOwner",
          `Function ${candidate} has more than one frontend owner`,
        );
      }
      const expected = EXPECTED_OWNER.get(candidate);
      if (expected !== targetKind) {
        throw new FormatFrontendError(
          "frontendOwnerMismatch",
          `Function ${candidate} belongs to ${expected ?? "no known target"}, not ${targetKind}`,
        );
      }
      ownedHere.add(candidate);
      functionOwners.set(candidate, targetKind);
      functionIds.push(candidate);
    }
    const rawQuery = descriptorValue.queryFunctionId;
    if (rawQuery !== null
      && (typeof rawQuery !== "string" || !isKnownFunction(rawQuery))) {
      throw new FormatFrontendError(
        "unknownFunction",
        `Frontend module declares unknown Query function ${String(rawQuery)}`,
      );
    }
    const queryFunctionId = rawQuery as FormatFunctionId | null;
    if (queryFunctionId !== EXPECTED_QUERY_FUNCTION[targetKind]) {
      throw new FormatFrontendError(
        "invalidModule",
        `${targetKind} must declare ${EXPECTED_QUERY_FUNCTION[targetKind]} as its Query function`,
      );
    }
    if (!ownedHere.has(queryFunctionId)) {
      throw new FormatFrontendError(
        "undeclaredProjectedFunction",
        `${targetKind} Query function ${queryFunctionId} is not declared by its descriptor`,
      );
    }
    if (moduleValue.dispatchOperation !== dispatchFormatOperation) {
      throw new FormatFrontendError(
        "invalidModule",
        `${targetKind} must use the bounded format operation transport`,
      );
    }
    const projectRoute = moduleValue.projectRoute as FormatFrontendModule["projectRoute"];
    const descriptor = Object.freeze({
      targetKind,
      functionIds: Object.freeze([...functionIds]),
      queryFunctionId,
    });
    byTarget.set(targetKind, Object.freeze({
      descriptor,
      dispatchOperation: dispatchFormatOperation,
      projectRoute: (
        route: Parameters<FormatFrontendModule["projectRoute"]>[0],
        admitted: AdmittedFormatFunctions,
      ) => projectRoute(route, admitted),
    }));
  }
  return byTarget;
}

class AdmittedFormatFunctionRegistry implements AdmittedFormatFunctions {
  readonly snapshot: ReadonlyMap<FormatFunctionId, FormatFunctionSnapshot>;
  readonly #modules: ReadonlyMap<ManagedFormatTargetKind, FormatFrontendModule>;

  constructor(
    decisions: Map<FormatFunctionId, FormatFunctionDecision>,
    modules: Map<ManagedFormatTargetKind, FormatFrontendModule>,
  ) {
    const ownerByFunction = new Map<FormatFunctionId, ManagedFormatTargetKind>();
    for (const [targetKind, module] of modules) {
      for (const id of module.descriptor.functionIds) ownerByFunction.set(id, targetKind);
    }
    const snapshotEntries = ALL_FORMAT_FUNCTION_IDS.map((id) => {
      const owner = EXPECTED_OWNER.get(id);
      if (owner === undefined) {
        throw new FormatFrontendError("unknownFunction", `Missing catalog owner for ${id}`);
      }
      const decision = decisions.get(id) ?? "notSelected";
      if (decision === "available" && ownerByFunction.get(id) !== owner) {
        throw new FormatFrontendError(
          "availableWithoutFrontendOwner",
          `Available function ${id} has no matching frontend owner`,
        );
      }
      return [id, Object.freeze({ id, owner, decision })] as const;
    });
    const snapshot = new FrozenReadonlyMap(snapshotEntries);
    validateAvailableClosure(snapshot, FORMAT_FUNCTION_REQUIRES);
    this.snapshot = snapshot;
    this.#modules = new FrozenReadonlyMap(modules);
    Object.freeze(this);
  }

  decision(functionId: FormatFunctionId): FormatFunctionSnapshot {
    const value = this.snapshot.get(functionId);
    if (value === undefined) {
      throw new FormatFrontendError(
        "unknownFunction",
        `Unknown format function ${String(functionId)}`,
      );
    }
    return value;
  }

  requireAvailable(functionId: FormatFunctionId): FormatFunctionSnapshot {
    const value = this.decision(functionId);
    if (value.decision !== "available") {
      throw new FormatFrontendError(
        "functionUnavailable",
        `Format function ${functionId} is ${value.decision}`,
      );
    }
    return value;
  }

  projectRoute(route: Parameters<AdmittedFormatFunctions["projectRoute"]>[0]): FormatFrontendRouteProjection {
    const routeValue = objectRecord(route);
    const targetKind = routeValue?.kind;
    if (targetKind !== "parquetFile" && targetKind !== "paimonTable") {
      throw new FormatFrontendError(
        "unsupportedTargetKind",
        `No admitted frontend module for ${String(targetKind)}`,
      );
    }
    const module = this.#modules.get(targetKind);
    if (module === undefined) {
      throw new FormatFrontendError(
        "unsupportedTargetKind",
        `No admitted frontend module for ${targetKind}`,
      );
    }
    const projection: unknown = module.projectRoute(route, this);
    return canonicalProjection(projection, module, this.snapshot);
  }

  projectQuery(
    targetKind: ManagedFormatTargetKind,
  ): ReturnType<AdmittedFormatFunctions["projectQuery"]> {
    const module = this.#modules.get(targetKind);
    if (module === undefined) {
      throw new FormatFrontendError(
        "unsupportedTargetKind",
        `No admitted frontend module for ${String(targetKind)}`,
      );
    }
    return projectFormatNativeAction(
      this,
      targetKind,
      "query",
      module.descriptor.queryFunctionId,
    );
  }
}

export function admitFormatFrontends(
  selections: readonly FormatFunctionSelection[],
  modules: readonly FormatFrontendModule[] = BUNDLED_FORMAT_FRONTEND_MODULES,
): AdmittedFormatFunctions {
  validateFormatFunctionDependencyGraph(FORMAT_FUNCTION_REQUIRES);
  if (!Array.isArray(selections)) {
    throw new FormatFrontendError("invalidSelection", "Function selections must be an array");
  }
  const decisions = new Map<FormatFunctionId, FormatFunctionDecision>();
  for (const rawSelection of selections as readonly unknown[]) {
    const selection = objectRecord(rawSelection);
    if (selection === null || typeof selection.id !== "string") {
      throw new FormatFrontendError("invalidSelection", "Invalid format function selection");
    }
    if (!isKnownFunction(selection.id)) {
      throw new FormatFrontendError(
        "unknownFunction",
        `Unknown format function ${selection.id}`,
      );
    }
    if (decisions.has(selection.id)) {
      throw new FormatFrontendError(
        "duplicateFunction",
        `Duplicate format function ${selection.id}`,
      );
    }
    if (!isKnownDecision(selection.decision)) {
      throw new FormatFrontendError(
        "invalidDecision",
        `Invalid decision for format function ${selection.id}`,
      );
    }
    decisions.set(selection.id, selection.decision);
  }
  return new AdmittedFormatFunctionRegistry(decisions, validateModules(modules));
}

export interface ReducedFormatFrontendSelection {
  readonly available?: readonly string[];
  readonly modules?: readonly FormatFrontendModule[];
}

/** Omitted known IDs are notSelected; intended for focused admission matrices. */
export function createReducedFormatFrontendsForTest({
  available = [],
  modules = BUNDLED_FORMAT_FRONTEND_MODULES,
}: ReducedFormatFrontendSelection = {}): AdmittedFormatFunctions {
  return admitFormatFrontends(
    available.map((id) => ({ id, decision: "available" as const })),
    modules,
  );
}

/** The one registry instance production code shares for this application lifetime. */
export const bundledFormatFrontends: AdmittedFormatFunctions = admitFormatFrontends(
  ALL_FORMAT_FUNCTION_IDS.map((id) => ({ id, decision: "available" })),
);
