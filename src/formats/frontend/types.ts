import type { ReactNode } from "react";
import type { PluginCapabilities, PluginCapabilityName } from "./pluginCapabilities";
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
  BoundedPage,
  ColumnChunkPage,
  DocumentOperationRef,
  DocumentRowsWindow,
  FileOverview,
  FileRoute,
  FileTabRoute,
  InspectionDataPreview,
  InspectionPageDetailState,
  InspectionPreviewScope,
  InspectionPreviewState,
  InspectionRoute,
  InspectionSessionBinding,
  InspectorActions,
  InspectorData,
  ParquetPageDetail,
  ParquetPagePage,
  ParquetLevels,
  ParquetLevelActions,
  QueryRun,
  QuickLookRequest,
  QuickLookState,
  RowGroup,
  SectionKey,
  SharedInspectorActions,
  TargetKind,
} from "../../types";
import type { MetadataRequestCoordinator } from "../../workbench/metadataRequestCoordinator";
import type {
  ParquetEvidenceAction,
  ParquetFileTabEvidenceSnapshot,
  ParquetSessionEvidenceSnapshot,
} from "./parquetEvidenceContract";
import type { DocumentEvidenceAction } from "./documentEvidenceContract";
import type {
  FormatFunctionId,
  FormatId,
} from "./catalog";
import type {
  FormatCapabilityDirectory,
  QualifiedFunctionImplementation,
} from "./directory";
export type { Translate } from "../../components/workbench/PaneNavigation";
export type { FormatFunctionId, FormatId } from "./catalog";

/** A Worker state under which activation may create a bounded host request. */
export type RequestableWorkerStatus = "notStarted" | "starting" | "ready";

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

/** Internal Workbench presentation adapter; complete plugins author through completePlugin. */
export interface FormatFrontendModule {
  readonly authoringVersion: "prisena-complete-frontend-v1";
  readonly pluginContributions: PluginCapabilities;
  readonly descriptor: FormatFrontendModuleDescriptor;
  /** Stable private File keys are admitted by the producing compiled plugin. */
  acceptPrivateFileRoute?(key: string): boolean;
  /** Opaque Session evidence retained by the owner Workbench. */
  readonly sessionState?: FormatSessionStateContribution;
  /** Opaque File-Tab payload; the owner Workbench retains it by producer. */
  readonly fileState?: FormatFileStateContribution;
  /** Keep this switch format-native; the producing plugin admits its own File Routes. */
  projectRoute(
    route: FileRoute,
    capabilities: FormatCapabilities,
  ): FormatFrontendRouteProjection;
  /** File presentation supplied by the complete-plugin adapter. */
  renderFile?(input: FormatFilePresentationInput): ReactNode;
  /** Metadata-capable modules project their typed Session data; source-only views omit it. */
  projectData?(input: FormatSessionDataProjectionInput): InspectorData;
  /** Present only when the module supplies data Preview admission and reading. */
  projectPreview?(
    route: FileRoute,
    capabilities: FormatCapabilities,
  ): FormatNativeActionProjection<"preview">;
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
  /** Complete plugins receive no Workspace reader or global dispatcher. */
  createScopedSessionIO?(
    runtime: ScopedSessionIORuntime,
  ): FormatSessionIOContribution;
  /** Format-native action binding for modules that expose structural File actions. */
  bindActions?(input: FormatSessionActionBindingInput): InspectorActions;
  /** Custom Quick Access labels; the complete-plugin adapter supplies route defaults. */
  routeLabel?(route: FileRoute, t: Translate): string;
  /** Initial SQL draft for a module that provides Query. */
  defaultQuery?(overview: FileOverview): string;
  /** Complete plugins map Section actions from bounded route context. */
  projectSectionRoute?(
    session: FormatSectionProjectionInput,
    route: InspectionRoute,
    section: SectionKey,
  ): InspectionRoute;
  /** Available field names for a module that provides SQL completion. */
  queryCompletionFields?(data: InspectorData): readonly string[];
  /** Map Quick Look subjects to Outline identities when that presentation is supplied. */
  projectQuickLookOutlineIds?(
    session: InspectionSessionBinding,
  ): ReadonlyMap<string, string>;
  /** Custom format-native navigation; simple source views use SDK defaults. */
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
  /**
   * Bounded structural windows the owner Workbench projects to Outline,
   * routes and I/O. `transitionStructure` is their only writer.
   */
  readRowGroups?(value: unknown): Readonly<{
    items: readonly RowGroup[];
    offset: number;
    limit: number;
    total: number;
  }>;
  readColumns?(value: unknown): Readonly<{
    columnPaths: Readonly<Record<number, string>>;
    columnChunks: Readonly<Record<number, ColumnChunkPage>>;
  }>;
  readPages?(value: unknown): Readonly<{
    pages: Readonly<Record<string, ParquetPagePage>>;
    outlinePages: Readonly<Record<string, ParquetPagePage>>;
  }>;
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
  /**
   * Plugin-private File-Tab evidence (`file-evidence/*` events, such as an
   * Inspection Document `rows` window); the Workbench has already checked the
   * Session, its producer and Tab ownership. Undefined declines the event.
   */
  transitionFileEvidence?(
    value: unknown,
    route: FileTabRoute,
    action: unknown,
    sessionClosing: boolean,
  ): unknown;
  /** Drop in-flight File-Tab readings when the Session is lost or closing. */
  discardPending?(value: unknown): unknown;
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
  readonly overview: FileOverview;
  /** The producer's own Session slot value, when it declares Session state. */
  readonly pluginSession?: unknown;
  /** The producer's own slot value of this File Tab, when it declares File state. */
  readonly pluginFile?: unknown;
  /** Bounded structural evidence for the current Parquet-first complete-plugin contract. */
  readonly parquet: Readonly<ParquetLevels>;
  readonly quickLook: Record<string, QuickLookState>;
  readonly preview: InspectionPreviewState | null;
  readonly pageDetail: InspectionPageDetailState | null;
  readonly query: QueryRun | null;
}

export interface FormatSectionProjectionInput {
  readonly overview: FileOverview;
  readonly firstRowGroupOrdinal: number | null;
}

export interface FormatScopedPreviewReadInput {
  readonly route: FileRoute;
  readonly scope: InspectionPreviewScope;
  readonly offset: number;
  readonly limit: number;
  /** Correlates diagnostics only; never authorizes a read or changes Preview semantics. */
  readonly diagnosticAttemptId?: string;
  /** One pre-admitted, exact-Session native read; no arbitrary Session or source reference. */
  readonly readRows: () => Promise<InspectionDataPreview>;
}

export interface FormatQuickLookProjection {
  readonly action: FormatNativeActionProjection<"quickLook">;
  readonly request: QuickLookRequest | null;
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
    sessionId: string, offset: number, limit: number,
  ) => Promise<BoundedPage<RowGroup>>;
  readonly readParquetColumnChunks: (
    sessionId: string, rowGroup: number, offset: number, limit: number,
  ) => Promise<ColumnChunkPage>;
  readonly readParquetPages: (
    sessionId: string, rowGroup: number, column: number,
    offset: number, limit: number,
  ) => Promise<ParquetPagePage>;
  readonly readParquetPageDetail: (
    sessionId: string, tabId: string, rowGroup: number,
    column: number, page: number,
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
}

/**
 * What the generic Inspection Document path reads and publishes for one
 * Session: only its producer's own Functions, slots and events, each checked
 * against the live Session, its producer epoch and, for a window, its Tab.
 */
export interface DocumentScopedSessionIORuntime {
  /** The live Session's overview; null once it is lost, closing or replaced. */
  readonly readOverview: (sessionId: string) => FileOverview | null;
  /** The producer's own Session slot value. */
  readonly readPluginSession: (sessionId: string) => unknown;
  /** The producer's own slot value of one of the Session's File Tabs. */
  readonly readPluginFile: (sessionId: string, tabId: string) => unknown;
  /** One retained projection of the producer's own Function, as private JSON. */
  readonly projectDocumentPage: (sessionId: string, operation: DocumentOperationRef) => Promise<unknown>;
  /** One `rows` window of the producer's own live read, decoded. */
  readonly readDocumentRows: (
    sessionId: string, tabId: string, operation: DocumentOperationRef, offset: number, limit: number,
  ) => Promise<DocumentRowsWindow>;
  readonly publishDocument: (action: DocumentEvidenceAction) => boolean;
  readonly nextDocumentRequestId: () => string;
}

/** Every scoped service a complete plugin's Session I/O may use. */
export type ScopedSessionIORuntime = ParquetScopedSessionIORuntime & DocumentScopedSessionIORuntime;

export interface FormatSessionIOContribution {
  ensureRouteData(sessionId: string, route: InspectionRoute): Promise<void>;
  initializeSession(sessionId: string, route: InspectionRoute): Promise<void>;
  /** Inspection Document plugins: project one deferred page again, or a table's `more`. */
  loadDocumentPage?(sessionId: string, pageId: string, blockIndex?: number): Promise<void>;
  /** Inspection Document plugins: read one `rows` window into a File Tab. */
  loadDocumentRows?(
    sessionId: string, tabId: string, pageId: string, blockIndex: number, offset: number,
  ): Promise<void>;
}

export interface FormatSessionActionBindingInput {
  readonly targetKind: TargetKind;
  readonly sharedActions: SharedInspectorActions;
  readonly parquetLevelActions: ParquetLevelActions;
  readonly openTarget: () => Promise<void>;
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
