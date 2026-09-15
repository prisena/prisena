import type { FileRoute, TargetKind } from "../../types";
import type { dispatchFormatOperation } from "../../api/formatOperation";

export type ManagedFormatTargetKind = "parquetFile" | "paimonTable";

export type ParquetFunctionId =
  | "parquet.recognize"
  | "parquet.open"
  | "parquet.schema"
  | "parquet.row-groups"
  | "parquet.column-chunks"
  | "parquet.pages"
  | "parquet.quick-look"
  | "parquet.preview"
  | "parquet.page-introspect"
  | "parquet.query"
  | "parquet.generate";

export type PaimonFunctionId =
  | "paimon.recognize"
  | "paimon.open"
  | "paimon.snapshot"
  | "paimon.schema"
  | "paimon.manifests"
  | "paimon.membership"
  | "paimon.layout"
  | "paimon.changelog"
  | "paimon.indexes"
  | "paimon.quick-look"
  | "paimon.logical-preview"
  | "paimon.query"
  | "paimon.generate"
  | "paimon.child.parquet.structure"
  | "paimon.child.parquet.preview"
  | "paimon.child.parquet.page-introspect"
  | "paimon.child.orc.structure"
  | "paimon.child.orc.preview"
  | "paimon.child.orc.stream-introspect"
  | "paimon.child.avro.structure"
  | "paimon.child.avro.preview"
  | "paimon.child.avro.block-detail";

export type FormatFunctionId = ParquetFunctionId | PaimonFunctionId;

/**
 * A defined function is either admitted by the frozen startup snapshot or
 * deliberately not selected for this application lifetime. Compilation is a
 * separate, coarser packaging decision.
 * `notProvided` is not a function decision: it means a requested native action
 * has no function counterpart and therefore carries no Function ID.
 */
export type FormatFunctionDecision = "available" | "notSelected";

export interface FormatFunctionSelection {
  /** Kept as a string so admission can reject untrusted manifest values. */
  readonly id: string;
  readonly decision: FormatFunctionDecision;
}

export interface FormatFunctionSnapshot {
  readonly id: FormatFunctionId;
  readonly owner: ManagedFormatTargetKind;
  readonly decision: FormatFunctionDecision;
}

export interface ProjectedFormatFunction {
  readonly functionId: FormatFunctionId;
  readonly decision: FormatFunctionDecision;
}

/**
 * Format actions stay named by their caller. A real function counterpart keeps
 * its startup decision; an action with no counterpart has no synthetic ID.
 */
export type FormatNativeActionProjection<Action extends string = string> =
  | {
      readonly kind: "function";
      readonly targetKind: TargetKind;
      readonly action: Action;
      readonly functionId: FormatFunctionId;
      readonly decision: FormatFunctionDecision;
    }
  | {
      readonly kind: "notProvided";
      readonly targetKind: TargetKind;
      readonly action: Action;
    }
  | {
      readonly kind: "notApplicable";
      readonly targetKind: TargetKind;
      readonly action: Action;
    }
  | {
      readonly kind: "unresolved";
      readonly targetKind: TargetKind;
      readonly action: Action;
      readonly required: "resolvedChildFormat";
    };

export interface FormatFrontendRouteProjection {
  readonly targetKind: ManagedFormatTargetKind;
  /** The one function that owns this exact format-native File Route. */
  readonly required: ProjectedFormatFunction;
}

export interface FormatFrontendModuleDescriptor {
  readonly targetKind: ManagedFormatTargetKind;
  readonly functionIds: readonly FormatFunctionId[];
  /** Workbench Query asks the descriptor directly; it is not a File Route. */
  readonly queryFunctionId: FormatFunctionId | null;
}

export interface AdmittedFormatFunctions {
  /** A runtime-immutable view over every known function decision. */
  readonly snapshot: ReadonlyMap<FormatFunctionId, FormatFunctionSnapshot>;
  decision(functionId: FormatFunctionId): FormatFunctionSnapshot;
  /** Reject an operation before it reaches native I/O when it is unavailable. */
  requireAvailable(functionId: FormatFunctionId): FormatFunctionSnapshot;
  /** Project only format-native File Routes through their owning adapter. */
  projectRoute(route: FileRoute): FormatFrontendRouteProjection;
  /** Project Workbench-owned Query from a descriptor without invoking an adapter. */
  projectQuery(
    targetKind: ManagedFormatTargetKind,
  ): FormatNativeActionProjection<"query">;
}

export interface FormatFrontendModule {
  readonly descriptor: FormatFrontendModuleDescriptor;
  /**
   * The one bounded native transport available to a format module. Operation
   * keys and private decoders remain private to that module.
   */
  readonly dispatchOperation: typeof dispatchFormatOperation;
  /**
   * Keep this switch format-native. A table module maps its own embedded files
   * rather than delegating them to a standalone file module.
   */
  projectRoute(
    route: FileRoute,
    admitted: AdmittedFormatFunctions,
  ): FormatFrontendRouteProjection;
}

export type FormatFrontendErrorCode =
  | "unknownFunction"
  | "invalidSelection"
  | "invalidDecision"
  | "duplicateFunction"
  | "duplicateTargetKind"
  | "duplicateFunctionOwner"
  | "frontendOwnerMismatch"
  | "availableWithoutFrontendOwner"
  | "unknownFunctionDependency"
  | "functionDependencyCycle"
  | "incompleteFunctionClosure"
  | "unsupportedTargetKind"
  | "routeTargetMismatch"
  | "conflictingChildRoute"
  | "resolvedChildFormatMismatch"
  | "invalidModule"
  | "invalidProjection"
  | "projectionTargetMismatch"
  | "undeclaredProjectedFunction"
  | "projectionDecisionMismatch"
  | "functionUnavailable"
  | "missingStartupProvider";

export class FormatFrontendError extends Error {
  readonly code: FormatFrontendErrorCode;

  constructor(code: FormatFrontendErrorCode, message: string) {
    super(message);
    this.name = "FormatFrontendError";
    this.code = code;
    Object.freeze(this);
  }
}

export function projectedFunction(
  admitted: AdmittedFormatFunctions,
  functionId: FormatFunctionId,
): ProjectedFormatFunction {
  const value = admitted.decision(functionId);
  return Object.freeze({ functionId, decision: value.decision });
}

/** Legacy formats remain statically available until their adapters migrate. */
export function formatFileRouteIsAvailable(
  admitted: AdmittedFormatFunctions,
  route: FileRoute,
): boolean {
  if (route.kind !== "parquetFile" && route.kind !== "paimonTable") return true;
  return admitted.projectRoute(route).required.decision === "available";
}

export function freezeRouteProjection(
  targetKind: ManagedFormatTargetKind,
  required: ProjectedFormatFunction,
): FormatFrontendRouteProjection {
  return Object.freeze({
    targetKind,
    required: Object.freeze({ ...required }),
  });
}

export function projectFormatNativeAction<Action extends string>(
  admitted: AdmittedFormatFunctions,
  targetKind: TargetKind,
  action: Action,
  functionId: FormatFunctionId | null,
): FormatNativeActionProjection<Action> {
  if (functionId === null) {
    return Object.freeze({ kind: "notProvided", targetKind, action });
  }
  const value = admitted.decision(functionId);
  if (value.owner !== targetKind) {
    throw new FormatFrontendError(
      "frontendOwnerMismatch",
      `Function ${functionId} belongs to ${value.owner}, not ${targetKind}`,
    );
  }
  return Object.freeze({
    kind: "function",
    targetKind,
    action,
    functionId,
    decision: value.decision,
  });
}

/** The format has this action, but the current Route does not present it. */
export function notApplicableFormatNativeAction<Action extends string>(
  targetKind: TargetKind,
  action: Action,
): FormatNativeActionProjection<Action> {
  return Object.freeze({ kind: "notApplicable", targetKind, action });
}

/** The action cannot yet choose a child function without retained source data. */
export function unresolvedChildFormatAction<Action extends string>(
  targetKind: TargetKind,
  action: Action,
): FormatNativeActionProjection<Action> {
  return Object.freeze({
    kind: "unresolved",
    targetKind,
    action,
    required: "resolvedChildFormat",
  });
}
