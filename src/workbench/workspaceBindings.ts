import type {
  GenerationTabBinding,
  InspectionSessionBinding,
  InspectionTabBinding,
  InspectorActions,
  OpeningTabBinding,
  TargetKind,
  WorkspacePaneBinding,
  WorkspaceTabBinding,
} from "../types";
import { projectWorkspacePaneBindings } from "./workspaceSelectors";
import type { FormatCapabilities } from "../formats/frontend";
import type { InspectorWorkspaceState } from "./workspaceState";
import { samePaimonAccountPageRequest } from "./paimonCurrentRevisionState";

/**
 * Builds reducer-owned Pane bindings while preserving the identity of every
 * unchanged Pane projection. The action factory belongs to one projector
 * instance, so a reused binding also keeps valid action closures.
 */
export function createWorkspacePaneBindingsProjector(
  actionsForTab: (
    sessionId: string,
    tabId: string,
    targetKind: TargetKind,
  ) => InspectorActions,
  formatCapabilities?: FormatCapabilities,
): (state: InspectorWorkspaceState) => WorkspacePaneBinding[] {
  let previous: WorkspacePaneBinding[] = [];

  return (state) => {
    const projected = projectWorkspacePaneBindings(state, actionsForTab, formatCapabilities);
    const previousById = new Map(previous.map((pane) => [pane.id, pane]));
    const next = projected.map((pane) => {
      const prior = previousById.get(pane.id);
      return prior && samePaneBinding(prior, pane) ? prior : pane;
    });
    const unchanged = next.length === previous.length
      && next.every((pane, index) => pane === previous[index]);
    previous = unchanged ? previous : next;
    return previous;
  };
}

function samePaneBinding(
  left: WorkspacePaneBinding,
  right: WorkspacePaneBinding,
): boolean {
  const {
    id: leftId,
    tabs: leftTabs,
    activeTabId: leftActiveTabId,
    activeSession: leftActiveSession,
    activeGeneration: leftActiveGeneration,
    ...leftRemaining
  } = left;
  const {
    id: rightId,
    tabs: rightTabs,
    activeTabId: rightActiveTabId,
    activeSession: rightActiveSession,
    activeGeneration: rightActiveGeneration,
    ...rightRemaining
  } = right;
  assertNoRemainingFields(leftRemaining);
  assertNoRemainingFields(rightRemaining);
  return leftId === rightId
    && leftActiveTabId === rightActiveTabId
    && sameTabList(leftTabs, rightTabs)
    && sameSessionBinding(leftActiveSession, rightActiveSession)
    && sameGenerationBinding(leftActiveGeneration, rightActiveGeneration);
}

function sameTabList(
  left: readonly WorkspaceTabBinding[],
  right: readonly WorkspaceTabBinding[],
): boolean {
  return left.length === right.length
    && left.every((tab, index) => sameTabBinding(tab, right[index]));
}

/**
 * Destructured with a rest, like every other binding comparator here: the rest
 * is what makes a field added to `OpeningTabBinding` a compile error rather
 * than a value that silently drops out of the memo comparison. `target` and
 * `heldPhaseUnits` are compared by reference because the reducer holds one
 * object per attempt and returns the previous one when the values repeat.
 */
function sameOpeningBinding(
  left: OpeningTabBinding,
  right: OpeningTabBinding,
): boolean {
  const {
    tabId: leftTabId,
    kind: leftKind,
    openRequestId: leftOpenRequestId,
    target: leftTarget,
    attempt: leftAttempt,
    deadlineSeconds: leftDeadlineSeconds,
    heldPhaseUnits: leftHeldPhaseUnits,
    cancellable: leftCancellable,
    failure: leftFailure,
    hasError: leftHasError,
    closing: leftClosing,
    ...leftRemaining
  } = left;
  const {
    tabId: rightTabId,
    kind: rightKind,
    openRequestId: rightOpenRequestId,
    target: rightTarget,
    attempt: rightAttempt,
    deadlineSeconds: rightDeadlineSeconds,
    heldPhaseUnits: rightHeldPhaseUnits,
    cancellable: rightCancellable,
    failure: rightFailure,
    hasError: rightHasError,
    closing: rightClosing,
    ...rightRemaining
  } = right;
  assertNoRemainingFields(leftRemaining);
  assertNoRemainingFields(rightRemaining);
  return leftTabId === rightTabId
    && leftKind === rightKind
    && leftOpenRequestId === rightOpenRequestId
    && leftTarget === rightTarget
    && leftAttempt === rightAttempt
    && leftDeadlineSeconds === rightDeadlineSeconds
    && leftHeldPhaseUnits === rightHeldPhaseUnits
    && leftCancellable === rightCancellable
    && leftFailure === rightFailure
    && leftHasError === rightHasError
    && leftClosing === rightClosing;
}

function sameGenerationBinding(
  left: GenerationTabBinding | null,
  right: GenerationTabBinding | null,
): boolean {
  if (!left || !right) return left === right;
  const {
    tabId: leftTabId,
    kind: leftKind,
    jobId: leftJobId,
    snapshot: leftSnapshot,
    hasError: leftHasError,
    closing: leftClosing,
    ...leftRemaining
  } = left;
  const {
    tabId: rightTabId,
    kind: rightKind,
    jobId: rightJobId,
    snapshot: rightSnapshot,
    hasError: rightHasError,
    closing: rightClosing,
    ...rightRemaining
  } = right;
  assertNoRemainingFields(leftRemaining);
  assertNoRemainingFields(rightRemaining);
  return leftTabId === rightTabId
    && leftKind === rightKind
    && leftJobId === rightJobId
    && leftSnapshot === rightSnapshot
    && leftHasError === rightHasError
    && leftClosing === rightClosing;
}

function sameTabBinding(
  left: WorkspaceTabBinding,
  right: WorkspaceTabBinding,
): boolean {
  if (left.kind === "opening" || right.kind === "opening") {
    return left.kind === "opening" && right.kind === "opening"
      && sameOpeningBinding(left, right);
  }
  if (left.kind === "generation" || right.kind === "generation") {
    return left.kind === "generation" && right.kind === "generation"
      && sameGenerationBinding(left, right);
  }
  if (left.kind === "file") {
    if (right.kind !== "file") return false;
    const {
      sessionId: leftSessionId,
      targetKind: leftTargetKind,
      sourceName: leftSourceName,
      sourcePath: leftSourcePath,
      sourceRevision: leftSourceRevision,
      fileSize: leftFileSize,
      modifiedAt: leftModifiedAt,
      openedAt: leftOpenedAt,
      duplicateOrdinal: leftDuplicateOrdinal,
      presentation: leftPresentation,
      resourceReport: leftResourceReport,
      hasError: leftHasError,
      closing: leftClosing,
      tabId: leftTabId,
      kind: leftKind,
      route: leftRoute,
      queryProgress: leftQueryProgress,
      ...leftRemaining
    } = left;
    const {
      sessionId: rightSessionId,
      targetKind: rightTargetKind,
      sourceName: rightSourceName,
      sourcePath: rightSourcePath,
      sourceRevision: rightSourceRevision,
      fileSize: rightFileSize,
      modifiedAt: rightModifiedAt,
      openedAt: rightOpenedAt,
      duplicateOrdinal: rightDuplicateOrdinal,
      presentation: rightPresentation,
      resourceReport: rightResourceReport,
      hasError: rightHasError,
      closing: rightClosing,
      tabId: rightTabId,
      kind: rightKind,
      route: rightRoute,
      queryProgress: rightQueryProgress,
      ...rightRemaining
    } = right;
    assertNoRemainingFields(leftRemaining);
    assertNoRemainingFields(rightRemaining);
    return leftSessionId === rightSessionId
      && leftTargetKind === rightTargetKind
      && leftSourceName === rightSourceName
      && leftSourcePath === rightSourcePath
      && leftSourceRevision === rightSourceRevision
      && leftFileSize === rightFileSize
      && leftModifiedAt === rightModifiedAt
      && leftOpenedAt === rightOpenedAt
      && leftDuplicateOrdinal === rightDuplicateOrdinal
      && leftPresentation === rightPresentation
      && leftResourceReport === rightResourceReport
      && leftHasError === rightHasError
      && leftClosing === rightClosing
      && leftTabId === rightTabId
      && leftKind === rightKind
      && leftRoute === rightRoute
      && leftQueryProgress === rightQueryProgress;
  }
  if (right.kind !== "run") return false;
  const {
    sessionId: leftSessionId,
    targetKind: leftTargetKind,
    sourceName: leftSourceName,
    sourcePath: leftSourcePath,
    sourceRevision: leftSourceRevision,
    fileSize: leftFileSize,
    modifiedAt: leftModifiedAt,
    openedAt: leftOpenedAt,
    duplicateOrdinal: leftDuplicateOrdinal,
    presentation: leftPresentation,
    resourceReport: leftResourceReport,
    hasError: leftHasError,
    closing: leftClosing,
    tabId: leftTabId,
    kind: leftKind,
    route: leftRoute,
    runId: leftRunId,
    producer: leftProducer,
    ...leftRemaining
  } = left;
  const {
    sessionId: rightSessionId,
    targetKind: rightTargetKind,
    sourceName: rightSourceName,
    sourcePath: rightSourcePath,
    sourceRevision: rightSourceRevision,
    fileSize: rightFileSize,
    modifiedAt: rightModifiedAt,
    openedAt: rightOpenedAt,
    duplicateOrdinal: rightDuplicateOrdinal,
    presentation: rightPresentation,
    resourceReport: rightResourceReport,
    hasError: rightHasError,
    closing: rightClosing,
    tabId: rightTabId,
    kind: rightKind,
    route: rightRoute,
    runId: rightRunId,
    producer: rightProducer,
    ...rightRemaining
  } = right;
  assertNoRemainingFields(leftRemaining);
  assertNoRemainingFields(rightRemaining);
  return leftSessionId === rightSessionId
    && leftTargetKind === rightTargetKind
    && leftSourceName === rightSourceName
    && leftSourcePath === rightSourcePath
    && leftSourceRevision === rightSourceRevision
    && leftFileSize === rightFileSize
    && leftModifiedAt === rightModifiedAt
    && leftOpenedAt === rightOpenedAt
    && leftDuplicateOrdinal === rightDuplicateOrdinal
    && leftPresentation === rightPresentation
    && leftResourceReport === rightResourceReport
    && leftHasError === rightHasError
    && leftClosing === rightClosing
    && leftTabId === rightTabId
    && leftKind === rightKind
    && leftRoute === rightRoute
    && leftRunId === rightRunId
    && leftProducer === rightProducer;
}

function sameSessionBinding(
  left: InspectionSessionBinding | null,
  right: InspectionSessionBinding | null,
): boolean {
  if (!left || !right) return left === right;
  const {
    tab: leftTab,
    route: leftRoute,
    data: leftData,
    runSnapshot: leftRunSnapshot,
    runPages: leftRunPages,
    producer: leftProducer,
    outline: leftOutline,
    latestRun: leftLatestRun,
    ui: leftUi,
    actions: leftActions,
    ...leftRemaining
  } = left;
  const {
    tab: rightTab,
    route: rightRoute,
    data: rightData,
    runSnapshot: rightRunSnapshot,
    runPages: rightRunPages,
    producer: rightProducer,
    outline: rightOutline,
    latestRun: rightLatestRun,
    ui: rightUi,
    actions: rightActions,
    ...rightRemaining
  } = right;
  assertNoRemainingFields(leftRemaining);
  assertNoRemainingFields(rightRemaining);
  // Action objects are operational wiring. The projector instance owns the
  // factory, so newly allocated action objects are intentionally ignored.
  void leftActions;
  void rightActions;
  return sameTabBinding(leftTab, rightTab)
    && leftRoute === rightRoute
    && sameInspectorData(leftData, rightData)
    && leftRunSnapshot === rightRunSnapshot
    && leftRunPages === rightRunPages
    && leftProducer === rightProducer
    && sameOutlineState(leftOutline, rightOutline)
    && leftLatestRun === rightLatestRun
    && sameInspectorUiState(leftUi, rightUi);
}

function sameOutlineState(
  left: InspectionSessionBinding["outline"],
  right: InspectionSessionBinding["outline"],
): boolean {
  if (!left || !right) return left === right;
  return left.pages === right.pages
    && left.pendingColumn?.rowGroup === right.pendingColumn?.rowGroup
    && left.pendingColumn?.offset === right.pendingColumn?.offset
    && left.pendingPage?.rowGroup === right.pendingPage?.rowGroup
    && left.pendingPage?.column === right.pendingPage?.column
    && left.pendingPage?.offset === right.pendingPage?.offset;
}

function sameInspectorData(
  left: InspectionSessionBinding["data"],
  right: InspectionSessionBinding["data"],
): boolean {
  if (left.targetKind === "parquetFile" && right.targetKind === "parquetFile") {
    const {
      targetKind: leftTargetKind,
      overview: leftOverview,
      quickLook: leftQuickLook,
      rowGroups: leftRowGroups,
      rowGroupOffset: leftRowGroupOffset,
      rowGroupLimit: leftRowGroupLimit,
      rowGroupTotal: leftRowGroupTotal,
      columnPaths: leftColumnPaths,
      columnChunks: leftColumnChunks,
      pages: leftPages,
      preview: leftPreview,
      pageDetail: leftPageDetail,
      query: leftQuery,
      ...leftRemaining
    } = left;
    const {
      targetKind: rightTargetKind,
      overview: rightOverview,
      quickLook: rightQuickLook,
      rowGroups: rightRowGroups,
      rowGroupOffset: rightRowGroupOffset,
      rowGroupLimit: rightRowGroupLimit,
      rowGroupTotal: rightRowGroupTotal,
      columnPaths: rightColumnPaths,
      columnChunks: rightColumnChunks,
      pages: rightPages,
      preview: rightPreview,
      pageDetail: rightPageDetail,
      query: rightQuery,
      ...rightRemaining
    } = right;
    assertNoRemainingFields(leftRemaining);
    assertNoRemainingFields(rightRemaining);
    return leftTargetKind === rightTargetKind
      && leftOverview === rightOverview
      && leftQuickLook === rightQuickLook
      && leftRowGroups === rightRowGroups
      && leftRowGroupOffset === rightRowGroupOffset
      && leftRowGroupLimit === rightRowGroupLimit
      && leftRowGroupTotal === rightRowGroupTotal
      && leftColumnPaths === rightColumnPaths
      && leftColumnChunks === rightColumnChunks
      && leftPages === rightPages
      && leftPreview === rightPreview
      && leftPageDetail === rightPageDetail
      && leftQuery === rightQuery;
  }
  if (left.targetKind === "paimonTable" && right.targetKind === "paimonTable") {
    const {
      targetKind: leftTargetKind,
      overview: leftOverview,
      quickLook: leftQuickLook,
      sessionProjection: leftSessionProjection,
      manifests: leftManifests,
      manifestEntries: leftManifestEntries,
      nested: leftNested,
      nestedOrc: leftNestedOrc,
      nestedAvro: leftNestedAvro,
      preview: leftPreview,
      pageDetail: leftPageDetail,
      query: leftQuery,
      ...leftRemaining
    } = left;
    const {
      targetKind: rightTargetKind,
      overview: rightOverview,
      quickLook: rightQuickLook,
      sessionProjection: rightSessionProjection,
      manifests: rightManifests,
      manifestEntries: rightManifestEntries,
      nested: rightNested,
      nestedOrc: rightNestedOrc,
      nestedAvro: rightNestedAvro,
      preview: rightPreview,
      pageDetail: rightPageDetail,
      query: rightQuery,
      ...rightRemaining
    } = right;
    assertNoRemainingFields(leftRemaining);
    assertNoRemainingFields(rightRemaining);
    return leftTargetKind === rightTargetKind
      && leftOverview === rightOverview
      && leftQuickLook === rightQuickLook
      && leftSessionProjection.currentRevision === rightSessionProjection.currentRevision
      && leftSessionProjection.currentRevisionRootPending
        === rightSessionProjection.currentRevisionRootPending
      && leftSessionProjection.currentRevisionRootError
        === rightSessionProjection.currentRevisionRootError
      && leftSessionProjection.currentRevisionPage
        === rightSessionProjection.currentRevisionPage
      && leftSessionProjection.currentRevisionPagePending?.requestId
        === rightSessionProjection.currentRevisionPagePending?.requestId
      && leftSessionProjection.currentRevisionPageError?.message
        === rightSessionProjection.currentRevisionPageError?.message
      && (
        leftSessionProjection.currentRevisionPageError === null
          ? rightSessionProjection.currentRevisionPageError === null
          : rightSessionProjection.currentRevisionPageError !== null
            && samePaimonAccountPageRequest(
              leftSessionProjection.currentRevisionPageError.request,
              rightSessionProjection.currentRevisionPageError.request,
            )
      )
      && leftSessionProjection.outlineAccountPages
        === rightSessionProjection.outlineAccountPages
      && leftSessionProjection.retainedText.snapshotJson.committed
        === rightSessionProjection.retainedText.snapshotJson.committed
      && leftSessionProjection.retainedText.snapshotJson.pending
        === rightSessionProjection.retainedText.snapshotJson.pending
      && leftSessionProjection.retainedText.snapshotJson.error
        === rightSessionProjection.retainedText.snapshotJson.error
      && leftSessionProjection.retainedText.schemaJson.committed
        === rightSessionProjection.retainedText.schemaJson.committed
      && leftSessionProjection.retainedText.schemaJson.pending
        === rightSessionProjection.retainedText.schemaJson.pending
      && leftSessionProjection.retainedText.schemaJson.error
        === rightSessionProjection.retainedText.schemaJson.error
      && leftSessionProjection.currentRevisionRawValue?.reference
        === rightSessionProjection.currentRevisionRawValue?.reference
      && leftSessionProjection.currentRevisionRawValue?.data
        === rightSessionProjection.currentRevisionRawValue?.data
      && leftSessionProjection.currentRevisionRawValue?.pending
        === rightSessionProjection.currentRevisionRawValue?.pending
      && leftSessionProjection.currentRevisionRawValue?.error
        === rightSessionProjection.currentRevisionRawValue?.error
      && leftManifests === rightManifests
      && leftManifestEntries === rightManifestEntries
      && leftNested === rightNested
      && leftNestedOrc === rightNestedOrc
      && leftNestedAvro === rightNestedAvro
      && leftPreview === rightPreview
      && leftPageDetail === rightPageDetail
      && leftQuery === rightQuery;
  }
  if (left.targetKind === "icebergTable" && right.targetKind === "icebergTable") {
    const {
      targetKind: leftTargetKind,
      overview: leftOverview,
      quickLook: leftQuickLook,
      revisionRoot: leftRevisionRoot,
      revisionRootPending: leftRevisionRootPending,
      revisionRootError: leftRevisionRootError,
      currentPage: leftCurrentPage,
      currentPagePending: leftCurrentPagePending,
      currentPageError: leftCurrentPageError,
      outlinePages: leftOutlinePages,
      retainedValue: leftRetainedValue,
      retainedValuePending: leftRetainedValuePending,
      retainedValueError: leftRetainedValueError,
      nested: leftNested,
      nestedOrc: leftNestedOrc,
      nestedAvro: leftNestedAvro,
      preview: leftPreview,
      pageDetail: leftPageDetail,
      query: leftQuery,
      ...leftRemaining
    } = left;
    const {
      targetKind: rightTargetKind,
      overview: rightOverview,
      quickLook: rightQuickLook,
      revisionRoot: rightRevisionRoot,
      revisionRootPending: rightRevisionRootPending,
      revisionRootError: rightRevisionRootError,
      currentPage: rightCurrentPage,
      currentPagePending: rightCurrentPagePending,
      currentPageError: rightCurrentPageError,
      outlinePages: rightOutlinePages,
      retainedValue: rightRetainedValue,
      retainedValuePending: rightRetainedValuePending,
      retainedValueError: rightRetainedValueError,
      nested: rightNested,
      nestedOrc: rightNestedOrc,
      nestedAvro: rightNestedAvro,
      preview: rightPreview,
      pageDetail: rightPageDetail,
      query: rightQuery,
      ...rightRemaining
    } = right;
    assertNoRemainingFields(leftRemaining);
    assertNoRemainingFields(rightRemaining);
    return leftTargetKind === rightTargetKind
      && leftOverview === rightOverview
      && leftQuickLook === rightQuickLook
      && leftRevisionRoot === rightRevisionRoot
      && leftRevisionRootPending === rightRevisionRootPending
      && leftRevisionRootError === rightRevisionRootError
      && leftCurrentPage === rightCurrentPage
      && leftCurrentPagePending?.requestId === rightCurrentPagePending?.requestId
      && leftCurrentPageError === rightCurrentPageError
      && leftOutlinePages === rightOutlinePages
      && leftRetainedValue === rightRetainedValue
      && leftRetainedValuePending === rightRetainedValuePending
      && leftRetainedValueError === rightRetainedValueError
      && leftNested === rightNested
      && leftNestedOrc === rightNestedOrc
      && leftNestedAvro === rightNestedAvro
      && leftPreview === rightPreview
      && leftPageDetail === rightPageDetail
      && leftQuery === rightQuery;
  }
  if (left.targetKind === "deltaTable" && right.targetKind === "deltaTable") {
    return left.overview === right.overview
      && left.quickLook === right.quickLook
      && left.revisionRoot === right.revisionRoot
      && left.revisionRootPending === right.revisionRootPending
      && left.revisionRootError === right.revisionRootError
      && left.currentPage === right.currentPage
      && left.currentPageRequest === right.currentPageRequest
      && left.currentPagePending?.requestId === right.currentPagePending?.requestId
      && left.currentPageError === right.currentPageError
      && left.outlinePages === right.outlinePages
      && left.retainedRaw === right.retainedRaw
      && left.retainedRawPending === right.retainedRawPending
      && left.retainedRawError === right.retainedRawError
      && left.nested === right.nested
      && left.preview === right.preview
      && left.pageDetail === right.pageDetail
      && left.query === right.query;
  }
  if(left.targetKind==="hudiTable"&&right.targetKind==="hudiTable")return left.overview===right.overview&&left.quickLook===right.quickLook&&left.revisionRoot===right.revisionRoot&&left.revisionRootPending===right.revisionRootPending&&left.revisionRootError===right.revisionRootError&&left.currentPage===right.currentPage&&left.currentPageRequest===right.currentPageRequest&&left.currentPagePending?.requestId===right.currentPagePending?.requestId&&left.currentPageError===right.currentPageError&&left.outlinePages===right.outlinePages&&left.retainedRaw===right.retainedRaw&&left.retainedRawPending===right.retainedRawPending&&left.retainedRawError===right.retainedRawError&&left.nested===right.nested&&left.preview===right.preview&&left.pageDetail===right.pageDetail&&left.query===right.query;
  // Different target kinds are never the same Inspector Data.
  return false;
}

function sameInspectorUiState(
  left: InspectionSessionBinding["ui"],
  right: InspectionSessionBinding["ui"],
): boolean {
  const {
    activeSection: leftActiveSection,
    selectedRowGroup: leftSelectedRowGroup,
    selectedColumn: leftSelectedColumn,
    queryDraft: leftQueryDraft,
    busy: leftBusy,
    error: leftError,
    errorCategory: leftErrorCategory,
    quickLookExpanded: leftQuickLookExpanded,
    quickLookHover: leftQuickLookHover,
    quickLookRowFilter: leftQuickLookRowFilter,
    ...leftRemaining
  } = left;
  const {
    activeSection: rightActiveSection,
    selectedRowGroup: rightSelectedRowGroup,
    selectedColumn: rightSelectedColumn,
    queryDraft: rightQueryDraft,
    busy: rightBusy,
    error: rightError,
    errorCategory: rightErrorCategory,
    quickLookExpanded: rightQuickLookExpanded,
    quickLookHover: rightQuickLookHover,
    quickLookRowFilter: rightQuickLookRowFilter,
    ...rightRemaining
  } = right;
  assertNoRemainingFields(leftRemaining);
  assertNoRemainingFields(rightRemaining);
  return leftActiveSection === rightActiveSection
    && leftSelectedRowGroup === rightSelectedRowGroup
    && leftSelectedColumn === rightSelectedColumn
    && leftQueryDraft === rightQueryDraft
    && leftBusy === rightBusy
    && leftError === rightError
    && leftErrorCategory === rightErrorCategory
    && leftQuickLookExpanded === rightQuickLookExpanded
    && leftQuickLookHover === rightQuickLookHover
    && leftQuickLookRowFilter === rightQuickLookRowFilter;
}

function assertNoRemainingFields(value: Record<PropertyKey, never>): void {
  void value;
}
