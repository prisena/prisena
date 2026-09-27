import type { PluginCapabilities, PluginCapabilityName } from "./pluginCapabilities";
import type { DocumentBlockRenderer } from "../../components/document/documentBlockRenderer";
import type {
  DocumentOverview,
  DocumentSessionView,
  FileRoute,
  TargetKind,
} from "../../types";
import {
  isKnownFormatFunctionId,
  type FormatFunctionId,
  type FormatId,
} from "./catalog";
import type {
  FormatCapabilityDirectory,
  OperationClass,
  QualifiedFunctionImplementation,
  WorkerAvailabilityStatus,
} from "./directory";
export type { Translate } from "../../components/workbench/PaneNavigation";
export type { FormatFunctionId, FormatId } from "./catalog";

/** A Worker state under which activation may create a bounded host request. */
export type RequestableWorkerStatus = Extract<WorkerAvailabilityStatus, "notStarted" | "starting" | "ready">;

/**
 * Why a declared Function cannot be requested right now. Each reason names the
 * scope that failed: the Worker entry, the Host's root, this realm's
 * synchronization, or the fixed build that never declared it.
 */
export type FormatFunctionUnavailableReason =
  | "workerFailed"
  | "workerStopping"
  | "workerRejected"
  | "rootFailed"
  | "rootStopping"
  | "syncFault"
  | "notDeclared";

/**
 * Function Callability (ADR-0145): derived from the live directory, never
 * copied into a format module and never an authorization. `requestable` is a
 * presentation fact; native admission still decides every call.
 */
export type FormatFunctionCallability =
  | { readonly state: "syncing" }
  | {
      readonly state: "requestable";
      readonly workerStatus: RequestableWorkerStatus;
      readonly entryReference: string;
      readonly epochReference: string | null;
    }
  | {
      readonly state: "unavailable";
      readonly reason: FormatFunctionUnavailableReason;
      readonly entryReference: string | null;
      /** One safe fixed code explaining the scope's failure, when the directory carries one. */
      readonly code: string | null;
    };

export type RequestableFormatFunctionCallability = Extract<
  FormatFunctionCallability,
  { state: "requestable" }
>;

export interface FormatCapabilityProjection {
  readonly functionId: FormatFunctionId;
  readonly owner: TargetKind;
  readonly callability: FormatFunctionCallability;
  /** The verified qualified implementation of the selected Worker, when any. */
  readonly implementation: QualifiedFunctionImplementation | null;
}

export interface ProjectedFormatFunction {
  readonly functionId: FormatFunctionId;
  readonly callability: FormatFunctionCallability;
}

/**
 * Format actions stay named by their caller. A real Function counterpart keeps
 * its live Callability; an action with no counterpart has no synthetic ID.
 */
export type FormatNativeActionProjection<Action extends string = string> =
  | {
      readonly kind: "function";
      readonly targetKind: TargetKind;
      readonly action: Action;
      readonly functionId: FormatFunctionId;
      readonly callability: FormatFunctionCallability;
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
    };

export interface FormatFrontendRouteProjection {
  readonly targetKind: TargetKind;
  /** The one Function that owns this exact format-native File Route. */
  readonly required: ProjectedFormatFunction;
}

export interface FormatFrontendModuleDescriptor {
  readonly pluginId: string;
  readonly providerId: string;
  readonly capabilities: readonly PluginCapabilityName[];
  readonly targetKind: TargetKind;
  readonly formatId: FormatId;
  /** Exactly this plugin's manifest Functions that the build compiles. */
  readonly functionIds: readonly FormatFunctionId[];
  /** Workbench Query asks the descriptor directly; it is not a File Route. */
  readonly queryFunctionId?: FormatFunctionId;
}

export type FormatCapabilityPhase = "syncing" | "synced" | "faulted";

/**
 * The one narrow facade every route, Tool, Outline, Query and I/O consumer
 * reads. It hides directory revisions, Worker tables and events; a new facade
 * replaces the old one atomically whenever the realm's directory changes.
 */
/** New requests may name a provider; a retained Session also pins its entry and epoch. */
export interface FormatProviderSelection {
  readonly workerGroupId: string;
  readonly entryReference?: string;
  readonly epochReference?: string;
}

export interface FormatCapabilities {
  frontendModule(targetKind: TargetKind): FormatFrontendModule;
  /** The compiled module of one producer, whatever target it presents; null when none. */
  providerModule(workerGroupId: string): FormatFrontendModule | null;
  readonly phase: FormatCapabilityPhase;
  /** A fresh facade over the same directory, bound to this producer without fallback. */
  forProvider(provider: FormatProviderSelection): FormatCapabilities;
  /** The last valid decoded directory this realm applied, if any. */
  readonly directory: FormatCapabilityDirectory | null;
  capability(functionId: FormatFunctionId): FormatCapabilityProjection;
  /** Reject an operation before native I/O when its Function is not requestable. */
  requireRequestable(functionId: FormatFunctionId): FormatCapabilityProjection;
  /** Project only format-native File Routes through their owning module. */
  projectRoute(route: FileRoute): FormatFrontendRouteProjection;
  /** Project Workbench-owned Query from a descriptor without invoking a module. */
  projectQuery(
    targetKind: TargetKind,
  ): FormatNativeActionProjection<"query">;
  /** Project a selected writer without guessing from a mutable format default. */
  projectGeneration(
    targetKind: TargetKind,
  ): FormatNativeActionProjection<"generate">;
}

/**
 * SQL defaults and completion of a plugin that declares Query. Plugins define
 * no Run type: the Worker runtime executes every Query and the Workbench
 * presents every Run.
 */
export interface DocumentQueryContribution {
  /** The first draft of a new Session's Query editor. */
  defaultQuery(overview: DocumentOverview): string;
  /** Field names the SQL editor offers, from what the Session has read so far. */
  queryCompletionFields(view: DocumentSessionView): readonly string[];
}

/**
 * One compiled plugin as the Workbench mounts it (ADR-0155 decision 5):
 * its identity, its Generate contribution, the renderers of its `custom`
 * block kinds and its SQL defaults. Everything else it presents is its
 * Inspection Document, drawn by the one renderer.
 */
export interface FormatFrontendModule {
  readonly descriptor: FormatFrontendModuleDescriptor;
  readonly pluginContributions: PluginCapabilities;
  /** Renderers of the producer's own `custom` block kinds, by kind. */
  readonly blockRenderers: Readonly<Record<string, DocumentBlockRenderer>>;
  /** Present exactly when the plugin declares Query. */
  readonly query?: DocumentQueryContribution;
}

export type FormatFrontendErrorCode =
  | "unknownFunction"
  | "duplicateFunctionOwner"
  | "frontendOwnerMismatch"
  | "incompleteModuleOwnership"
  | "unknownFunctionDependency"
  | "unsupportedTargetKind"
  | "routeTargetMismatch"
  | "invalidModule"
  | "invalidProjection"
  | "projectionTargetMismatch"
  | "undeclaredProjectedFunction"
  | "projectionCallabilityMismatch"
  | "functionUnavailable"
  | "missingCapabilityProvider";

export class FormatFrontendError extends Error {
  readonly code: FormatFrontendErrorCode;

  constructor(code: FormatFrontendErrorCode, message: string) {
    super(message);
    this.name = "FormatFrontendError";
    this.code = code;
    Object.freeze(this);
  }
}

export function isRequestableCallability(
  callability: FormatFunctionCallability,
): callability is RequestableFormatFunctionCallability {
  return callability.state === "requestable";
}

/** The presentation test every route, Tool and Outline gate shares. */
export function formatActionIsRequestable(
  action: FormatNativeActionProjection,
): boolean {
  return action.kind === "function" && isRequestableCallability(action.callability);
}

export function formatFunctionIsRequestable(
  capabilities: FormatCapabilities,
  functionId: FormatFunctionId,
): boolean {
  return isRequestableCallability(capabilities.capability(functionId).callability);
}

export function projectedFunction(
  capabilities: FormatCapabilities,
  functionId: FormatFunctionId,
): ProjectedFormatFunction {
  const value = capabilities.capability(functionId);
  return Object.freeze({ functionId, callability: value.callability });
}

/** File Routes are format-native; each registered producer owns its presentation. */
export function formatFileRouteIsRequestable(
  capabilities: FormatCapabilities,
  route: FileRoute,
): boolean {
  return isRequestableCallability(capabilities.projectRoute(route).required.callability);
}

export function freezeRouteProjection(
  targetKind: TargetKind,
  required: ProjectedFormatFunction,
): FormatFrontendRouteProjection {
  return Object.freeze({
    targetKind,
    required: Object.freeze({ ...required }),
  });
}

export function projectFormatNativeAction<Action extends string>(
  capabilities: FormatCapabilities,
  targetKind: TargetKind,
  action: Action,
  functionId: FormatFunctionId | null,
): FormatNativeActionProjection<Action> {
  if (functionId === null) {
    return Object.freeze({ kind: "notProvided", targetKind, action });
  }
  const value = capabilities.capability(functionId);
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
    callability: value.callability,
  });
}

/** The format has this action, but the current Route does not present it. */
export function notApplicableFormatNativeAction<Action extends string>(
  targetKind: TargetKind,
  action: Action,
): FormatNativeActionProjection<Action> {
  return Object.freeze({ kind: "notApplicable", targetKind, action });
}

/** What one document operation costs: zero source I/O, or a source read. */
export type DocumentOperationClass = Extract<OperationClass, "retainedProjection" | "liveRead">;

/**
 * The class the producer's directory implementation states for one Function a
 * document names; `null` while the directory states none, which callers treat
 * as a read that needs the reader's explicit action. Never the caller's guess.
 */
export function documentOperationClass(
  capabilities: FormatCapabilities,
  functionId: string,
): DocumentOperationClass | null {
  if (!isKnownFormatFunctionId(functionId)) return null;
  const operationClass = capabilities.capability(functionId).implementation?.class;
  return operationClass === "retainedProjection" || operationClass === "liveRead" ? operationClass : null;
}

/**
 * Whether the Session producer declares one Function a document names and it
 * can be requested now. A document names only its producer's own Functions;
 * native admission still decides every call.
 */
export function documentFunctionIsRequestable(
  capabilities: FormatCapabilities,
  module: FormatFrontendModule,
  functionId: string,
): boolean {
  return isKnownFormatFunctionId(functionId)
    && module.descriptor.functionIds.includes(functionId)
    && isRequestableCallability(capabilities.capability(functionId).callability);
}
