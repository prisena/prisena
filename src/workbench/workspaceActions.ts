import type {
  AvroFileEvidence,
  OrcFileEvidence,
  AvroBlock,
  AvroBlockDetail,
  AvroHeaderEvidence,
  AvroSchemaNode,
  ColumnChunkPage,
  GenerationSnapshot,
  InspectionRoute,
  IcebergPage,
  IcebergPageRequest,
  IcebergRetainedValueRequest,
  IcebergRetainedValueWindow,
  IcebergRevisionRoot,
  DeltaArenaRoot,
  DeltaPage,
  DeltaPageRequest,
  DeltaRetainedRawRequest,
  DeltaRetainedRawWindow,
  HudiArenaRoot,
  HudiAccountPage,
  HudiPageRequest,
  HudiRawRequest,
  HudiRawWindow,
  InspectorErrorCategory,
  OrcColumn,
  BoundedPage,
  OrcSchemaNode,
  OrcStream,
  OrcStreamDetail,
  OrcStripe,
  PaimonManifestEntryPage,
  PaimonManifestPage,
  PaimonAccountPage,
  PaimonAccountPageRequest,
  PaimonCurrentRevisionRoot,
  PaimonOutlineStructureRequest,
  PaimonRetainedValueWindow,
  PaneId,
  InspectionDataPreview,
  ParquetPageDetail,
  InspectionPreviewScope,
  PaimonPreviewScopeDisplay,
  ParquetPagePage,
  QueryResult,
  QuickLookAccount,
  QuickLookRequest,
  RowGroup,
  OpeningTarget,
  WorkspaceEntryPage,
  WorkspaceEntryRecognitionBatch,
  WorkspaceRoot,
  WorkspaceSplitDirection,
} from "../types";
import type { InspectionSessionSeed, SessionOpenPlacement } from "./workspaceState";
import type { PaimonOutlineStructureResult } from "./paimonOutlineStructureState";

export interface LiveWorkerEpoch {
  readonly entryReference: string;
  readonly epochReference: string | null;
  readonly status: string;
}

export type InspectorWorkspaceAction =
  | { type: "editor-window/detach"; tabId: string; windowId: string }
  | { type: "editor-window/return"; windowId: string }
  /** One Tab into an existing window of this Workspace; `null` is the main one. */
  | { type: "editor-window/move-tab"; tabId: string; windowId: string | null }
  /** Which window the reader is in, so a new Tab lands where they are looking. */
  | { type: "editor-window/focus"; windowId: string | null }
  /*
   * Every `workspace/open-*` action names its request. Root discovery used to
   * share these three by leaving the id off, which made
   * `{ type: "workspace/open-started", target, placement }` a well-typed way to
   * silently start a Root pick that dropped both fields. It has its own
   * `workspace-root/selection-*` names below.
   */
  | {
      type: "workspace/open-started";
      openRequestId: string;
      target?: OpeningTarget;
      placement?: SessionOpenPlacement;
      replaceTabId?: string;
    }
  | {
      type: "workspace/open-progress";
      openRequestId: string;
      snapshot: import("../types").OpenAttemptSnapshot;
    }
  | { type: "workspace/open-cancel-requested"; openRequestId: string; close?: boolean }
  | {
      type: "workspace/open-cancel-result";
      openRequestId: string;
      accepted: boolean;
    }
  | { type: "workspace/open-cancelled"; openRequestId: string }
  | { type: "workspace/open-failed"; error: string; openRequestId: string }
  | { type: "workspace-root/selection-started" }
  | { type: "workspace-root/selection-cancelled" }
  | { type: "workspace-root/selection-failed"; error: string }
  | {
      type: "workspace/set-error";
      error: string | null;
      category?: InspectorErrorCategory;
    }
  | { type: "session/dismiss-error"; sessionId: string }
  | {
      type: "session/close-started";
      sessionId: string;
      tabId: string;
      requestId: string;
    }
  | {
      type: "session/close-succeeded";
      sessionId: string;
      tabId: string;
      requestId: string;
    }
  | {
      type: "session/close-failed";
      sessionId: string;
      tabId: string;
      requestId: string;
      error: string;
    }
  | {
      /**
       * One valid directory snapshot reached this Workspace owner. Every live
       * Session whose exact Worker epoch is no longer current and ready is
       * marked lost atomically; nothing else about the directory enters state.
       */
      type: "workers/directory-applied";
      directoryRevision: string;
      workers: readonly LiveWorkerEpoch[];
    }
  | {
      type: "session/opened";
      openRequestId?: string;
      session: InspectionSessionSeed;
      placement: SessionOpenPlacement;
      /** Copies only draft and route; evidence and Run remain session-local. */
      copyFromSessionId?: string;
    }
  | { type: "workspace-root/added"; root: WorkspaceRoot }
  | {
      type: "workspace-root/native-synchronized";
      root: WorkspaceRoot | null;
    }
  | {
      type: "workspace-root/removal-started";
      rootId: string;
      requestId: string;
    }
  | {
      type: "workspace-root/removal-succeeded";
      rootId: string;
      requestId: string;
    }
  | {
      type: "workspace-root/removal-failed";
      rootId: string;
      requestId: string;
      error: string;
    }
  | {
      type: "workspace-entry/load-started";
      rootId: string;
      parentEntryId?: string;
      cursor?: string;
      requestId: string;
    }
  | {
      type: "workspace-entry/load-succeeded";
      rootId: string;
      parentEntryId?: string;
      cursor?: string;
      requestId: string;
      page: WorkspaceEntryPage;
    }
  | {
      type: "workspace-entry/load-failed";
      rootId: string;
      parentEntryId?: string;
      requestId: string;
      error: string;
    }
  | {
      type: "workspace-entry/recognition-succeeded";
      batch: WorkspaceEntryRecognitionBatch;
    }
  | { type: "pane/activate"; paneId: PaneId }
  | { type: "tab/activate"; paneId: PaneId; tabId: string }
  | { type: "tab/navigate"; sourceTabId: string; route: InspectionRoute }
  /**
   * Show a generation in a Pane (ADR-0092). A Tab already showing the same job
   * is activated instead of duplicated, so one job is one Tab.
   */
  | { type: "generation/tab-opened"; snapshot: GenerationSnapshot; paneId: PaneId }
  /** A newer reading of a running job; ignored by a Tab whose job has ended. */
  | { type: "generation/tab-synced"; snapshot: GenerationSnapshot }
  | { type: "session/set-query-draft"; sessionId: string; sql: string }
  | { type: "orc/schema-loaded"; sessionId: string; subjectKey: string; page: BoundedPage<OrcSchemaNode> }
  | { type: "orc/stripes-loaded"; sessionId: string; subjectKey: string; page: BoundedPage<OrcStripe> }
  | {
      type: "orc/columns-loaded";
      sessionId: string;
      subjectKey: string;
      stripe: number;
      page: BoundedPage<OrcColumn>;
    }
  | {
      type: "orc/streams-loaded";
      sessionId: string;
      subjectKey: string;
      key: string;
      page: BoundedPage<OrcStream>;
    }
  | {
      /** The decoder's own file-level reading, for a subject that is not a Target. */
      type: "format/file-evidence-loaded";
      sessionId: string;
      subjectKey: string;
      evidence:
        | { kind: "orcFile"; value: OrcFileEvidence }
        | { kind: "avroFile"; value: AvroFileEvidence };
    }
  | { type: "orc/metadata-failed"; sessionId: string; error: string }
  | { type: "avro/metadata-failed"; sessionId: string; error: string }
  | {
      type: "avro/structure-loaded";
      sessionId: string;
      subjectKey: string;
      header: AvroHeaderEvidence;
      schema: BoundedPage<AvroSchemaNode>;
      blocks: BoundedPage<AvroBlock>;
    }
  | {
      type: "avro/header-loaded";
      sessionId: string;
      subjectKey: string;
      header: AvroHeaderEvidence;
    }
  | {
      type: "avro/schema-loaded";
      sessionId: string;
      subjectKey: string;
      page: BoundedPage<AvroSchemaNode>;
    }
  | {
      type: "avro/blocks-loaded";
      sessionId: string;
      subjectKey: string;
      page: BoundedPage<AvroBlock>;
    }
  | {
      type: "avro/block-detail-started";
      sessionId: string;
      tabId: string;
      requestId: string;
      subjectKey: string;
      block: number;
    }
  | {
      type: "avro/block-detail-loaded";
      sessionId: string;
      tabId: string;
      requestId: string;
      subjectKey: string;
      block: number;
      detail: AvroBlockDetail;
    }
  | {
      type: "avro/block-detail-failed";
      sessionId: string;
      tabId: string;
      requestId: string;
      subjectKey: string;
      block: number;
      error: string;
    }
  | {
      type: "orc/stream-detail-started";
      sessionId: string;
      tabId: string;
      requestId: string;
      subjectKey: string;
      stripe: number;
      stream: number;
      offset: number;
      limit: number;
    }
  | {
      type: "orc/stream-detail-loaded";
      sessionId: string;
      tabId: string;
      requestId: string;
      subjectKey: string;
      key: string;
      detail: OrcStreamDetail;
    }
  | {
      type: "orc/stream-detail-failed";
      sessionId: string;
      tabId: string;
      requestId: string;
      subjectKey: string;
      stripe: number;
      stream: number;
      offset: number;
      limit: number;
      error: string;
    }
  | {
      type: "orc/stream-detail-dismissed";
      sessionId: string;
      tabId: string;
      subjectKey: string;
      stripe: number;
      stream: number;
    }
  | {
      type: "paimon-current/root-started";
      sessionId: string;
      targetRevision: string;
      requestId: string;
    }
  | {
      type: "paimon-current/root-loaded";
      sessionId: string;
      targetRevision: string;
      requestId: string;
      root: PaimonCurrentRevisionRoot;
    }
  | {
      type: "paimon-current/root-failed";
      sessionId: string;
      targetRevision: string;
      requestId: string;
      error: string;
    }
  | {
      type: "paimon-current/page-started";
      sessionId: string;
      targetRevision: string;
      owner: "route" | "outline";
      requestId: string;
      request: PaimonAccountPageRequest;
    }
  | {
      type: "paimon-current/page-loaded";
      sessionId: string;
      targetRevision: string;
      owner: "route" | "outline";
      requestId: string;
      request: PaimonAccountPageRequest;
      page: PaimonAccountPage;
    }
  | {
      type: "paimon-current/page-failed";
      sessionId: string;
      targetRevision: string;
      owner: "route" | "outline";
      requestId: string;
      request: PaimonAccountPageRequest;
      error: string;
    }
  | {
      type: "paimon-current/retained-text-started";
      sessionId: string;
      targetRevision: string;
      kind: "snapshotJson" | "schemaJson";
      retainedValueReference: string;
      requestId: string;
    }
  | {
      type: "paimon-current/retained-text-loaded";
      sessionId: string;
      targetRevision: string;
      kind: "snapshotJson" | "schemaJson";
      retainedValueReference: string;
      requestId: string;
      text: string;
    }
  | {
      type: "paimon-current/retained-text-failed";
      sessionId: string;
      targetRevision: string;
      kind: "snapshotJson" | "schemaJson";
      retainedValueReference: string;
      requestId: string;
      error: string;
    }
  /**
   * One Quick Look Account, keyed by `quickLookKey(request, fileReference)`
   * (ADR-0087). The key travels on the action rather than being rebuilt in the
   * reducer so the map is written under exactly the key the page looks it up
   * by; a reducer that minted its own would be a second grammar for the same
   * address.
   */
  | {
      type: "quick-look/started";
      sessionId: string;
      targetRevision: string;
      key: string;
      requestId: string;
      request: QuickLookRequest;
    }
  | {
      type: "quick-look/loaded";
      sessionId: string;
      targetRevision: string;
      key: string;
      requestId: string;
      account: QuickLookAccount;
    }
  | {
      type: "quick-look/failed";
      sessionId: string;
      targetRevision: string;
      key: string;
      requestId: string;
      error: string;
    }
  /** Tab state: the reader asked one subject's picture for the rows it capped. */
  | { type: "quick-look/expand"; tabId: string; key: string }
  /** Tab state: the one node the picture, the Outline and the page all ring. */
  | { type: "quick-look/hover"; tabId: string; key: string | null }
  /**
   * Tab state: which rows of one target's picture the reader is looking for.
   *
   * The key is the route's own unfiltered folded key, so one Tab can hold a
   * filter per subject it has visited; the text is what the input holds, and an
   * empty one removes the entry rather than storing a filter that narrows
   * nothing.
   */
  | { type: "quick-look/row-filter"; tabId: string; key: string; text: string }
  | {
      type: "paimon-current/root-started";
      sessionId: string;
      targetRevision: string;
      requestId: string;
    }
  | {
      type: "paimon-current/root-loaded";
      sessionId: string;
      targetRevision: string;
      requestId: string;
      root: PaimonCurrentRevisionRoot;
    }
  | {
      type: "paimon-current/root-failed";
      sessionId: string;
      targetRevision: string;
      requestId: string;
      error: string;
    }
  | {
      type: "paimon-current/page-started";
      sessionId: string;
      targetRevision: string;
      owner: "route" | "outline";
      requestId: string;
      request: PaimonAccountPageRequest;
    }
  | {
      type: "paimon-current/page-loaded";
      sessionId: string;
      targetRevision: string;
      owner: "route" | "outline";
      requestId: string;
      request: PaimonAccountPageRequest;
      page: PaimonAccountPage;
    }
  | {
      type: "paimon-current/page-failed";
      sessionId: string;
      targetRevision: string;
      owner: "route" | "outline";
      requestId: string;
      request: PaimonAccountPageRequest;
      error: string;
    }
  | {
      type: "paimon-current/retained-text-started";
      sessionId: string;
      targetRevision: string;
      kind: "snapshotJson" | "schemaJson";
      retainedValueReference: string;
      requestId: string;
    }
  | {
      type: "paimon-current/retained-text-loaded";
      sessionId: string;
      targetRevision: string;
      kind: "snapshotJson" | "schemaJson";
      retainedValueReference: string;
      requestId: string;
      text: string;
    }
  | {
      type: "paimon-current/retained-text-failed";
      sessionId: string;
      targetRevision: string;
      kind: "snapshotJson" | "schemaJson";
      retainedValueReference: string;
      requestId: string;
      error: string;
    }
  | {
      type: "paimon-current/raw-value-started";
      sessionId: string;
      targetRevision: string;
      retainedValueReference: string;
      requestId: string;
    }
  | {
      type: "paimon-current/raw-value-loaded";
      sessionId: string;
      targetRevision: string;
      retainedValueReference: string;
      requestId: string;
      window: PaimonRetainedValueWindow;
    }
  | {
      type: "paimon-current/raw-value-failed";
      sessionId: string;
      targetRevision: string;
      retainedValueReference: string;
      requestId: string;
      error: string;
    }
  | {
      type: "paimon-outline/structure-started";
      sessionId: string;
      targetRevision: string;
      requestId: string;
      request: PaimonOutlineStructureRequest;
    }
  | {
      type: "paimon-outline/structure-loaded";
      sessionId: string;
      targetRevision: string;
      requestId: string;
      request: PaimonOutlineStructureRequest;
      result: PaimonOutlineStructureResult;
    }
  | {
      type: "paimon-outline/structure-failed";
      sessionId: string;
      targetRevision: string;
      requestId: string;
      request: PaimonOutlineStructureRequest;
      error: string;
    }
  | {
      type: "iceberg/root-started";
      sessionId: string;
      targetRevision: string;
      requestId: string;
    }
  | {
      type: "iceberg/root-loaded";
      sessionId: string;
      targetRevision: string;
      requestId: string;
      root: IcebergRevisionRoot;
    }
  | {
      type: "iceberg/root-failed";
      sessionId: string;
      targetRevision: string;
      requestId: string;
      error: string;
    }
  | {
      type: "iceberg/page-started";
      sessionId: string;
      targetRevision: string;
      owner: "route" | "outline";
      requestId: string;
      request: IcebergPageRequest;
    }
  | {
      type: "iceberg/page-loaded";
      sessionId: string;
      targetRevision: string;
      owner: "route" | "outline";
      requestId: string;
      request: IcebergPageRequest;
      page: IcebergPage;
    }
  | {
      type: "iceberg/page-failed";
      sessionId: string;
      targetRevision: string;
      owner: "route" | "outline";
      requestId: string;
      request: IcebergPageRequest;
      error: string;
    }
  | {
      type: "iceberg/raw-started";
      sessionId: string;
      targetRevision: string;
      requestId: string;
      request: IcebergRetainedValueRequest;
    }
  | {
      type: "iceberg/raw-loaded";
      sessionId: string;
      targetRevision: string;
      requestId: string;
      request: IcebergRetainedValueRequest;
      window: IcebergRetainedValueWindow;
    }
  | {
      type: "iceberg/raw-failed";
      sessionId: string;
      targetRevision: string;
      requestId: string;
      request: IcebergRetainedValueRequest;
      error: string;
    }
  | { type: "delta/root-started"; sessionId: string; targetRevision: string; requestId: string }
  | { type: "delta/root-loaded"; sessionId: string; targetRevision: string; requestId: string; root: DeltaArenaRoot }
  | { type: "delta/root-failed"; sessionId: string; targetRevision: string; requestId: string; error: string }
  | { type: "delta/page-started"; sessionId: string; targetRevision: string; owner: "route" | "outline"; requestId: string; request: DeltaPageRequest }
  | { type: "delta/page-loaded"; sessionId: string; targetRevision: string; owner: "route" | "outline"; requestId: string; request: DeltaPageRequest; page: DeltaPage }
  | { type: "delta/page-failed"; sessionId: string; targetRevision: string; owner: "route" | "outline"; requestId: string; request: DeltaPageRequest; error: string }
  | { type: "delta/raw-started"; sessionId: string; targetRevision: string; requestId: string; request: DeltaRetainedRawRequest }
  | { type: "delta/raw-loaded"; sessionId: string; targetRevision: string; requestId: string; request: DeltaRetainedRawRequest; window: DeltaRetainedRawWindow }
  | { type: "delta/raw-failed"; sessionId: string; targetRevision: string; requestId: string; request: DeltaRetainedRawRequest; error: string }
  | {type:"hudi/root-started";sessionId:string;targetRevision:string;requestId:string}|{type:"hudi/root-loaded";sessionId:string;targetRevision:string;requestId:string;root:HudiArenaRoot}|{type:"hudi/root-failed";sessionId:string;targetRevision:string;requestId:string;error:string}|{type:"hudi/page-started";sessionId:string;targetRevision:string;owner:"route"|"outline";requestId:string;request:HudiPageRequest}|{type:"hudi/page-loaded";sessionId:string;targetRevision:string;owner:"route"|"outline";requestId:string;request:HudiPageRequest;page:HudiAccountPage}|{type:"hudi/page-failed";sessionId:string;targetRevision:string;owner:"route"|"outline";requestId:string;request:HudiPageRequest;error:string}|{type:"hudi/raw-started";sessionId:string;targetRevision:string;requestId:string;request:HudiRawRequest}|{type:"hudi/raw-loaded";sessionId:string;targetRevision:string;requestId:string;request:HudiRawRequest;window:HudiRawWindow}|{type:"hudi/raw-failed";sessionId:string;targetRevision:string;requestId:string;request:HudiRawRequest;error:string}
  | {
      type: "session/set-scroll";
      sessionId: string;
      route: InspectionRoute;
      top: number;
      left: number;
    }
  | {
      type: "metadata/row-groups-started";
      sessionId: string;
      requestId: string;
      subjectKey: string;
      offset: number;
      limit: number;
    }
  | {
      type: "metadata/manifests-started";
      sessionId: string;
      requestId: string;
      offset: number;
      limit: number;
    }
  | {
      type: "metadata/manifests-loaded";
      sessionId: string;
      requestId: string;
      page: PaimonManifestPage;
    }
  | {
      type: "metadata/manifests-failed";
      sessionId: string;
      requestId: string;
      offset: number;
      limit: number;
      error: string;
    }
  | {
      type: "metadata/manifest-entries-started";
      sessionId: string;
      requestId: string;
      manifest: string;
      offset: number;
      limit: number;
    }
  | {
      type: "metadata/manifest-entries-loaded";
      sessionId: string;
      requestId: string;
      manifest: string;
      page: PaimonManifestEntryPage;
    }
  | {
      type: "metadata/manifest-entries-failed";
      sessionId: string;
      requestId: string;
      manifest: string;
      offset: number;
      limit: number;
      error: string;
    }
  | {
      type: "metadata/row-groups-loaded";
      sessionId: string;
      requestId: string;
      subjectKey: string;
      page: { items: RowGroup[]; offset: number; limit: number; total: number };
    }
  | {
      type: "metadata/row-groups-failed";
      sessionId: string;
      requestId: string;
      subjectKey: string;
      offset: number;
      limit: number;
      error: string;
    }
  | {
      type: "metadata/column-chunks-started";
      sessionId: string;
      requestId: string;
      subjectKey: string;
      rowGroup: number;
      offset: number;
      limit: number;
    }
  | {
      type: "metadata/column-chunks-loaded";
      sessionId: string;
      requestId: string;
      subjectKey: string;
      rowGroup: number;
      page: ColumnChunkPage;
    }
  | {
      type: "metadata/column-chunks-failed";
      sessionId: string;
      requestId: string;
      subjectKey: string;
      rowGroup: number;
      offset: number;
      limit: number;
      error: string;
    }
  | {
      type: "metadata/outline-column-chunks-started";
      sessionId: string;
      requestId: string;
      subjectKey: string;
      rowGroup: number;
      offset: number;
      limit: number;
    }
  | {
      type: "metadata/outline-column-chunks-loaded";
      sessionId: string;
      requestId: string;
      subjectKey: string;
      rowGroup: number;
      page: ColumnChunkPage;
    }
  | {
      type: "metadata/outline-column-chunks-failed";
      sessionId: string;
      requestId: string;
      subjectKey: string;
      rowGroup: number;
      offset: number;
      limit: number;
      error: string;
    }
  | {
      type: "metadata/pages-started";
      sessionId: string;
      route: InspectionRoute;
      requestId: string;
      rowGroup: number;
      column: number;
      offset: number;
      limit: number;
    }
  | {
      type: "metadata/pages-loaded";
      sessionId: string;
      requestId: string;
      route: InspectionRoute;
      page: ParquetPagePage;
    }
  | {
      type: "metadata/pages-failed";
      sessionId: string;
      requestId: string;
      route: InspectionRoute;
      rowGroup: number;
      column: number;
      offset: number;
      limit: number;
      error: string;
    }
  | {
      type: "metadata/outline-pages-started";
      sessionId: string;
      requestId: string;
      subjectKey: string;
      rowGroup: number;
      column: number;
      offset: number;
      limit: number;
    }
  | {
      type: "metadata/outline-pages-loaded";
      sessionId: string;
      requestId: string;
      subjectKey: string;
      page: ParquetPagePage;
    }
  | {
      type: "metadata/outline-pages-failed";
      sessionId: string;
      requestId: string;
      subjectKey: string;
      rowGroup: number;
      column: number;
      offset: number;
      limit: number;
      error: string;
    }
  | {
      type: "preview/started";
      sessionId: string;
      tabId: string;
      requestId: string;
      scope: InspectionPreviewScope;
      scopeKey: string;
      scopeDisplay?: PaimonPreviewScopeDisplay;
      offset: number;
      limit: number;
    }
  | {
      type: "preview/loaded";
      sessionId: string;
      tabId: string;
      requestId: string;
      scope: InspectionPreviewScope;
      scopeKey: string;
      offset: number;
      limit: number;
      data: InspectionDataPreview;
    }
  | {
      type: "preview/failed";
      sessionId: string;
      tabId: string;
      requestId: string;
      scope: InspectionPreviewScope;
      scopeKey: string;
      offset: number;
      limit: number;
      error: string;
    }
  | { type: "preview/dismissed"; sessionId: string; tabId: string }
  | { type: "page-detail/dismissed"; sessionId: string; tabId: string }
  | {
      type: "page-detail/started";
      sessionId: string;
      tabId: string;
      requestId: string;
      subjectKey: string;
      rowGroup: number;
      column: number;
      page: number;
    }
  | {
      type: "page-detail/loaded";
      sessionId: string;
      tabId: string;
      requestId: string;
      subjectKey: string;
      rowGroup: number;
      column: number;
      page: number;
      data: ParquetPageDetail;
    }
  | {
      type: "page-detail/failed";
      sessionId: string;
      tabId: string;
      requestId: string;
      subjectKey: string;
      rowGroup: number;
      column: number;
      page: number;
      error: string;
    }
  | {
      type: "run/started";
      sessionId: string;
      tabId: string;
      /** Omitted for lifecycle-only observations; no SQL or clock is inferred. */
      execution?: import("../types").QueryExecutionProgress;
    }
  | {
      type: "run/succeeded";
      sessionId: string;
      tabId: string;
      query: QueryResult;
      attemptId?: string;
    }
  | { type: "run/failed"; sessionId: string; tabId: string; error: string; attemptId?: string }
  | { type: "run/canceled"; sessionId: string; tabId: string; attemptId: string }
  | { type: "run/progress"; sessionId: string; tabId: string; attemptId: string; reading: import("../types").QueryExecutionReading }
  | { type: "run/cancel-requested"; sessionId: string; tabId: string; attemptId: string }
  | { type: "run/cancel-refused"; sessionId: string; tabId: string; attemptId: string }
  | {
      type: "tab/move";
      tabId: string;
      targetPaneId: PaneId;
      targetIndex?: number;
    }
  | {
      type: "tab/split";
      tabId: string;
      targetPaneId: PaneId;
      direction: WorkspaceSplitDirection;
    }
  | { type: "tab/close"; tabId: string }
  | {
      type: "pane/move";
      sourcePaneId: PaneId;
      targetPaneId: PaneId;
    }
  | {
      type: "pane/split";
      sourcePaneId: PaneId;
      targetPaneId: PaneId;
      direction: WorkspaceSplitDirection;
    }
  | { type: "layout/set-split-ratio"; splitId: string; ratio: number };
