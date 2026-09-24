import type { ReactNode } from "react";
import type { ParquetPluginCapabilities, PluginCapabilityName } from "./pluginCapabilities";
import type { dispatchFormatOperation } from "../../api/formatOperation";
import type {
  InspectionNavigationLabels,
  InspectionNavigationNode,
} from "../../components/workbench/inspectionNavigationModel";
import type {
  InspectionOutlineLoad,
  InspectionOutlineRow,
} from "../../components/workbench/inspectionOutlineModel";
import type {
  BreadcrumbItem,
  Translate,
} from "../../components/workbench/PaneNavigation";
import type {
  AvroLevelActions,
  BoundedPage,
  ColumnChunkPage,
  DeltaLevelActions,
  FileOverview,
  FileRoute,
  FileTabRoute,
  HudiLevelActions,
  IcebergLevelActions,
  InspectionDataPreview,
  InspectionPageDetailState,
  InspectionPreviewScope,
  InspectionPreviewState,
  InspectionRoute,
  InspectionSessionBinding,
  InspectorActions,
  InspectorData,
  OrcLevelActions,
  PaimonLevelActions,
  ParquetPageDetail,
  ParquetPagePage,
  ParquetLevelActions,
  QueryResult,
  QuickLookRequest,
  QuickLookState,
  RowGroup,
  SectionKey,
  SharedInspectorActions,
  TargetKind,
} from "../../types";
import type { MetadataRequestCoordinator } from "../../workbench/metadataRequestCoordinator";
import type { WorkspaceDispatch } from "../../workbench/useWorkspaceReducer";
import type {
  InspectionSessionMetadataState,
  InspectionSessionState,
  InspectorWorkspaceState,
} from "../../workbench/workspaceState";
import type {
  ParquetEvidenceAction,
  ParquetFileTabEvidenceSnapshot,
  ParquetSessionEvidenceSnapshot,
} from "./parquetEvidenceContract";
import type {
  FormatFunctionId,
  ManagedFormatId,
  ManagedFormatTargetKind,
} from "./catalog";
import type {
  FormatCapabilityDirectory,
  QualifiedFunctionImplementation,
} from "./directory";
export type { Translate } from "../../components/workbench/PaneNavigation";

export type {
  AvroFunctionId,
  CsvFunctionId,
  DeltaFunctionId,
  FormatFunctionId,
  HudiFunctionId,
  IcebergFunctionId,
  ManagedFormatId,
  ManagedFormatTargetKind,
  OrcFunctionId,
  PaimonFunctionId,
  ParquetFunctionId
} from "./catalog";

/** A Worker state under which activation may create a bounded host request. */
export type RequestableWorkerStatus = "checking" | "notStarted" | "starting" | "ready";

/**
 * Why a declared Function cannot be requested right now. Each reason names the
 * scope that failed: the Worker entry, the root inventory/contract, this
 * realm's synchronization, or the fixed build that never declared it.
 */
export type FormatFunctionUnavailableReason =
  | "workerFailed"
  | "workerStopping"
  | "workerRejected"
  | "rootFailed"
  | "rootStopping"
  | "rootRejected"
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
  readonly owner: ManagedFormatTargetKind;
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
    }
  | {
      readonly kind: "unresolved";
      readonly targetKind: TargetKind;
      readonly action: Action;
      readonly required: "resolvedChildFormat";
    };

export interface FormatFrontendRouteProjection {
  readonly targetKind: ManagedFormatTargetKind;
  /** The one Function that owns this exact format-native File Route. */
  readonly required: ProjectedFormatFunction;
}

export interface FormatFrontendModuleDescriptor {
  readonly pluginId?: string;
  readonly providerId?: string;
  readonly legacyDefault?: boolean;
  readonly capabilities?: readonly PluginCapabilityName[];
  readonly targetKind: ManagedFormatTargetKind;
  readonly formatId: ManagedFormatId;
  /** Exactly the generated catalog's Functions for this format, in catalog order. */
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
  frontendModule(targetKind: ManagedFormatTargetKind): FormatFrontendModule;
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
    targetKind: ManagedFormatTargetKind,
  ): FormatNativeActionProjection<"query">;
  /** Project a selected writer without guessing from a mutable format default. */
  projectGeneration(
    targetKind: ManagedFormatTargetKind,
  ): FormatNativeActionProjection<"generate">;
}

export interface FormatFrontendModule {
  readonly pluginContributions?: ParquetPluginCapabilities;
  readonly descriptor: FormatFrontendModuleDescriptor;
  /** Stable private File keys are admitted by the producing compiled plugin. */
  acceptPrivateFileRoute?(key: string): boolean;
  /** Opaque Session evidence retained by the owner Workbench. */
  readonly sessionState?: FormatSessionStateContribution;
  /** Opaque File-Tab payload; the owner Workbench retains it by producer. */
  readonly fileState?: FormatFileStateContribution;
  /** Legacy development modules retain their bounded operation transport. */
  readonly dispatchOperation?: typeof dispatchFormatOperation;
  /**
   * Keep this switch format-native. A table module maps its own embedded files
   * rather than delegating them to a standalone file module.
   */
  projectRoute(
    route: FileRoute,
    capabilities: FormatCapabilities,
  ): FormatFrontendRouteProjection;
  /** Optional during migration; complete modules own their File presentation. */
  renderFile?(input: FormatFilePresentationInput): ReactNode;
  /** Optional during migration; complete modules project their typed Session data. */
  projectData?(input: FormatSessionDataProjectionInput): InspectorData;
  /** Optional during migration; complete modules own Preview admission and reading. */
  projectPreview?(
    route: FileRoute,
    capabilities: FormatCapabilities,
  ): FormatNativeActionProjection<"preview">;
  readPreview?(input: FormatPreviewReadInput): Promise<InspectionDataPreview>;
  /** A complete plugin reads only through one Host-bound request, never a Session handle. */
  readScopedPreview?(input: FormatScopedPreviewReadInput): Promise<InspectionDataPreview>;
  projectQuickLook?(
    route: FileRoute,
    capabilities: FormatCapabilities,
  ): FormatQuickLookProjection;
  projectPageIntrospect?(
    route: FileRoute,
    capabilities: FormatCapabilities,
  ): FormatNativeActionProjection<"pageIntrospect">;
  projectStreamIntrospect?(
    route: FileRoute,
    capabilities: FormatCapabilities,
  ): FormatNativeActionProjection<"streamIntrospect">;
  projectBlockDetail?(
    route: FileRoute,
    capabilities: FormatCapabilities,
  ): FormatNativeActionProjection<"blockDetail">;
  /** Optional during migration; complete modules own their Session read plan. */
  createSessionIO?(
    runtime: FormatSessionIORuntime,
  ): FormatSessionIOContribution;
  /** Complete Parquet plugins receive no Workspace reader or global dispatcher. */
  createScopedSessionIO?(
    runtime: ParquetScopedSessionIORuntime,
  ): FormatSessionIOContribution;
  /** Optional during migration; complete modules bind their typed File actions. */
  bindActions?(input: FormatSessionActionBindingInput): InspectorActions;
  /** Optional during migration; complete modules name their Quick Access routes. */
  routeLabel?(route: FileRoute, t: Translate): string;
  /** Optional during migration; complete modules seed their logical Query draft. */
  defaultQuery?(overview: FileOverview): string;
  /** Optional during migration; complete modules map legacy Section actions. */
  projectSectionRoute?(
    session: InspectionSessionState,
    route: InspectionRoute,
    section: SectionKey,
  ): InspectionRoute;
  /** Optional during migration; complete modules project SQL completion fields. */
  queryCompletionFields?(data: InspectorData): readonly string[];
  /** Optional during migration; complete modules map Quick Look nodes to Outline ids. */
  projectQuickLookOutlineIds?(
    session: InspectionSessionBinding,
  ): ReadonlyMap<string, string>;
  /** Optional during migration; complete modules own their format-native tree. */
  projectNavigation?(
    session: InspectionSessionBinding,
    labels: InspectionNavigationLabels,
  ): InspectionNavigationNode;
  projectOutline?(
    session: InspectionSessionBinding,
    labels: InspectionNavigationLabels,
    expandedIds: ReadonlySet<string>,
  ): readonly InspectionOutlineRow[];
  outlineAncestorIds?(session: InspectionSessionBinding): readonly string[];
  outlineLoadIsAvailable?(
    load: InspectionOutlineLoad,
    capabilities: FormatCapabilities,
  ): boolean;
  outlineRouteAllowsExpansion?(
    route: InspectionRoute | null,
    capabilities: FormatCapabilities,
    session: InspectionSessionBinding,
  ): boolean;
  projectBreadcrumbs?(
    session: InspectionSessionBinding,
    items: readonly BreadcrumbItem[],
    t: Translate,
  ): BreadcrumbItem[];
}

export interface FormatSessionStateContribution {
  create(overview: FileOverview): unknown;
  readQuickLook?(value: unknown): Readonly<Record<string, QuickLookState>>;
  transitionQuickLook?(value: unknown, action: unknown, closing: boolean): unknown;
  discardPending?(value: unknown): unknown;
  /** Temporary bounded structural projection for the Parquet-first cutover. */
  readRowGroups?(value: unknown): Readonly<{
    items: readonly RowGroup[];
    offset: number;
    limit: number;
    total: number;
  }>;
  withRowGroups?(value: unknown, page: BoundedPage<RowGroup>): unknown;
  readColumns?(value: unknown): Readonly<{
    columnPaths: Readonly<Record<number, string>>;
    columnChunks: Readonly<Record<number, ColumnChunkPage>>;
  }>;
  transitionColumns?(value: unknown, event: unknown): unknown;
  readPages?(value: unknown): Readonly<{
    pages: Readonly<Record<string, ParquetPagePage>>;
    outlinePages: Readonly<Record<string, ParquetPagePage>>;
  }>;
  transitionPages?(value: unknown, event: unknown): unknown;
  readStructuralPending?(value: unknown): Readonly<{
    pendingMetadata: unknown;
    pendingOutlineColumn: unknown;
    pendingOutlinePage: unknown;
  }>;
  transitionStructure?(
    value: unknown,
    action: unknown,
    context: FormatStructureTransitionContext,
  ): FormatStructureTransitionOutcome | undefined;
  navigateStructure?(value: unknown, route: InspectionRoute): unknown;
}

export interface FormatStructureTransitionContext {
  readonly closing: boolean;
  readonly running: boolean;
  readonly previewBusy: boolean;
  readonly routeIsOpen: boolean;
}

export interface FormatStructureTransitionOutcome {
  readonly value: unknown;
  readonly error?: "clear" | { readonly message: string };
}

export interface FormatFileStateContribution {
  create(): unknown;
  readQuickLookUi?(value: unknown): Readonly<{
    expanded: readonly string[];
    hoverKey: string | null;
    rowFilter: Readonly<Record<string, string>>;
  }>;
  transitionQuickLookUi?(value: unknown, action: unknown): unknown;
  /** Shared Preview Tool projection is optional for a plugin. */
  readPreview?(value: unknown): InspectionPreviewState | null;
  withPreview?(value: unknown, preview: InspectionPreviewState | null): unknown;
  /** Shared Page Detail Tool projection is optional for a plugin. */
  readPageDetail?(value: unknown): InspectionPageDetailState | null;
  withPageDetail?(
    value: unknown,
    pageDetail: InspectionPageDetailState | null,
  ): unknown;
  /** Plugin-private transition; the Workbench has already checked Tab ownership. */
  transitionPageDetail?(
    value: unknown,
    route: FileTabRoute,
    action: unknown,
    sessionClosing: boolean,
  ): unknown;
  /** Undefined means the Preview action was not accepted. */
  transitionPreview?(
    value: unknown,
    route: FileTabRoute,
    action: unknown,
    busy: boolean,
  ): unknown;
}

export interface FormatFilePresentationInput {
  readonly session: InspectionSessionBinding;
  readonly route: FileRoute;
  readonly capabilities: FormatCapabilities;
  readonly tableScroll: number;
  rememberTableScroll(value: number): void;
  onNavigate(route: InspectionRoute): void;
}

export interface FormatSessionDataProjectionInput {
  readonly session: InspectionSessionState;
  readonly route: InspectionRoute;
  readonly overview: FileOverview;
  readonly metadata: InspectionSessionMetadataState;
  readonly quickLook: Record<string, QuickLookState>;
  readonly preview: InspectionPreviewState | null;
  readonly pageDetail: InspectionPageDetailState | null;
  readonly query: QueryResult | null;
}

export interface FormatPreviewReadInput {
  readonly sessionId: string;
  readonly route: FileRoute;
  readonly scope: InspectionPreviewScope;
  readonly offset: number;
  readonly limit: number;
  /** Correlates diagnostics only; never authorizes a read or changes Preview semantics. */
  readonly diagnosticAttemptId?: string;
}

export interface FormatScopedPreviewReadInput extends Omit<FormatPreviewReadInput, "sessionId"> {
  /** One pre-admitted, exact-Session native read; no arbitrary Session or source reference. */
  readonly readRows: () => Promise<InspectionDataPreview>;
}

export interface FormatQuickLookProjection {
  readonly action: FormatNativeActionProjection<"quickLook">;
  readonly request: QuickLookRequest | null;
  readonly fileReference?: string;
  /** Private member format whose retained identity must be admitted first. */
  readonly privateFileFormat?: "parquet" | "orc" | "avro";
}

/** Common lifecycle services available to one statically linked format module. */
export interface FrontendScopeLease {
  readonly signal: AbortSignal;
  current(): boolean;
  release(): void;
}

export type { ParquetEvidenceAction } from "./parquetEvidenceContract";

/** Complete Parquet contributions see only the evidence used by their reader. */
export interface ParquetScopedSessionIORuntime {
  /** Live, producer-checked Session evidence; never the Workspace collection. */
  readonly readSession: (sessionId: string) => ParquetSessionEvidenceSnapshot | null;
  /** The exact File Tab of that Session, for Tab-owned Page Detail only. */
  readonly readFileTab: (sessionId: string, tabId: string) => ParquetFileTabEvidenceSnapshot | null;
  /** Parquet actions pass through the owner Session/Tab/producer gate. */
  readonly publishParquet: (action: ParquetEvidenceAction) => boolean;
  /** Native reads are admitted for the producing Session; Detail also binds its File Tab. */
  readonly readParquetRowGroups: (
    sessionId: string, offset: number, limit: number, fileReference?: string,
  ) => Promise<BoundedPage<RowGroup>>;
  readonly readParquetColumnChunks: (
    sessionId: string, rowGroup: number, offset: number, limit: number, fileReference?: string,
  ) => Promise<ColumnChunkPage>;
  readonly readParquetPages: (
    sessionId: string, rowGroup: number, column: number,
    offset: number, limit: number, fileReference?: string,
  ) => Promise<ParquetPagePage>;
  readonly readParquetPageDetail: (
    sessionId: string, tabId: string, rowGroup: number,
    column: number, page: number, fileReference?: string,
  ) => Promise<ParquetPageDetail>;
  readonly formatFunctions: FormatCapabilities;
  readonly metadataRequests: MetadataRequestCoordinator;
  readonly nextMetadataRequestId: () => string;
  readonly nextDetailRequestId: () => string;
  /** Temporary adapter while Parquet structural reads move to bound contexts. */
  readonly acquireParquetSessionLease: (sessionId: string) => FrontendScopeLease | null;
  readonly acquireParquetTabLease: (sessionId: string, tabId: string) => FrontendScopeLease | null;
  readonly routeIsOpen: (sessionId: string, route: InspectionRoute) => boolean;
  readonly ensureQuickLook: (sessionId: string, route: InspectionRoute) => Promise<void>;
  readonly admitPrivateFileReference: (
    sessionId: string,
    fileReference: string | undefined,
  ) => Promise<boolean>;
  readonly admitNestedDetail: (
    sessionId: string,
    route: InspectionRoute,
  ) => Promise<boolean>;
}

/** Development-format adapter; complete plugins never receive these global handles. */
export interface FormatSessionIORuntime extends ParquetScopedSessionIORuntime {
  readonly getWorkspace: () => InspectorWorkspaceState;
  readonly dispatch: WorkspaceDispatch;
  /** Hydrate a table-owned Parquet member using its opaque File Reference. */
  readonly ensurePrivateParquetRoute: (sessionId: string, route: InspectionRoute) => Promise<void>;
}

export interface FormatSessionIOContribution {
  ensureRouteData(sessionId: string, route: InspectionRoute): Promise<void>;
  initializeSession(sessionId: string, route: InspectionRoute): Promise<void>;
}

export interface FormatSessionActionBindingInput {
  readonly targetKind: ManagedFormatTargetKind;
  readonly sharedActions: SharedInspectorActions;
  readonly parquetLevelActions: ParquetLevelActions;
  readonly orcLevelActions: OrcLevelActions;
  readonly avroLevelActions: AvroLevelActions;
  readonly icebergLevelActions: IcebergLevelActions;
  readonly deltaLevelActions: DeltaLevelActions;
  readonly hudiLevelActions: HudiLevelActions;
  readonly paimonLevelActions: PaimonLevelActions;
  readonly openTarget: () => Promise<void>;
}

export type FormatFrontendErrorCode =
  | "invalidCatalog"
  | "unknownFunction"
  | "duplicateTargetKind"
  | "duplicateFunctionOwner"
  | "frontendOwnerMismatch"
  | "incompleteModuleOwnership"
  | "unknownFunctionDependency"
  | "functionDependencyCycle"
  | "unsupportedTargetKind"
  | "routeTargetMismatch"
  | "conflictingChildRoute"
  | "resolvedChildFormatMismatch"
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

/** Every File Route is format-native now; each of the eight modules owns its own. */
export function formatFileRouteIsRequestable(
  capabilities: FormatCapabilities,
  route: FileRoute,
): boolean {
  return isRequestableCallability(capabilities.projectRoute(route).required.callability);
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

/** The action cannot yet choose a child Function without retained source data. */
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
