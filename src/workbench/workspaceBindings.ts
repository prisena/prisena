import type {
  GenerationTabBinding,
  InspectionSessionBinding,
  OpeningTabBinding,
  SessionActions,
  WorkspacePaneBinding,
  WorkspaceTabBinding,
} from "../types";
import { projectWorkspacePaneBindings } from "./workspaceSelectors";
import type { InspectorWorkspaceState } from "./workspaceState";

/**
 * Builds reducer-owned Pane bindings while preserving the identity of every
 * unchanged Pane projection. The action factory belongs to one projector
 * instance, so a reused binding also keeps valid action closures.
 */
export function createWorkspacePaneBindingsProjector(
  actionsForTab: (sessionId: string, tabId: string) => SessionActions,
): (state: InspectorWorkspaceState) => WorkspacePaneBinding[] {
  let previous: WorkspacePaneBinding[] = [];

  return (state) => {
    const projected = projectWorkspacePaneBindings(state, actionsForTab);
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
      producer: leftProducer,
      closeHeld: leftCloseHeld,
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
      producer: rightProducer,
      closeHeld: rightCloseHeld,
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
      && leftProducer === rightProducer
      && leftCloseHeld === rightCloseHeld;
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
    displayOrdinal: leftDisplayOrdinal,
    pinned: leftPinned,
    profileDisclosure: leftProfileDisclosure,
    evidenceViews: leftEvidenceViews,
    execution: leftExecution,
    producer: leftProducer,
    closeHeld: leftCloseHeld,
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
    displayOrdinal: rightDisplayOrdinal,
    pinned: rightPinned,
    profileDisclosure: rightProfileDisclosure,
    evidenceViews: rightEvidenceViews,
    execution: rightExecution,
    producer: rightProducer,
    closeHeld: rightCloseHeld,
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
    && leftDisplayOrdinal === rightDisplayOrdinal
    && leftPinned === rightPinned
    && leftProfileDisclosure === rightProfileDisclosure
    && leftEvidenceViews === rightEvidenceViews
    && leftExecution === rightExecution
    && leftProducer === rightProducer
    && leftCloseHeld === rightCloseHeld;
}

function sameSessionBinding(
  left: InspectionSessionBinding | null,
  right: InspectionSessionBinding | null,
): boolean {
  if (!left || !right) return left === right;
  const {
    tab: leftTab,
    route: leftRoute,
    document: leftDocument,
    runSnapshot: leftRunSnapshot,
    runEvidence: leftRunEvidence,
    runExecution: leftRunExecution,
    runAddresses: leftRunAddresses,
    producer: leftProducer,
    query: leftQuery,
    ui: leftUi,
    actions: leftActions,
    ...leftRemaining
  } = left;
  const {
    tab: rightTab,
    route: rightRoute,
    document: rightDocument,
    runSnapshot: rightRunSnapshot,
    runEvidence: rightRunEvidence,
    runExecution: rightRunExecution,
    runAddresses: rightRunAddresses,
    producer: rightProducer,
    query: rightQuery,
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
    && leftDocument === rightDocument
    && leftRunSnapshot === rightRunSnapshot
    && leftRunEvidence === rightRunEvidence
    && leftRunExecution === rightRunExecution
    && leftRunAddresses === rightRunAddresses
    && leftProducer === rightProducer
    && leftQuery === rightQuery
    && sameSessionUiState(leftUi, rightUi);
}

function sameSessionUiState(
  left: InspectionSessionBinding["ui"],
  right: InspectionSessionBinding["ui"],
): boolean {
  const {
    queryDraft: leftQueryDraft,
    busy: leftBusy,
    error: leftError,
    errorCategory: leftErrorCategory,
    ...leftRemaining
  } = left;
  const {
    queryDraft: rightQueryDraft,
    busy: rightBusy,
    error: rightError,
    errorCategory: rightErrorCategory,
    ...rightRemaining
  } = right;
  assertNoRemainingFields(leftRemaining);
  assertNoRemainingFields(rightRemaining);
  return leftQueryDraft === rightQueryDraft
    && leftBusy === rightBusy
    && leftError === rightError
    && leftErrorCategory === rightErrorCategory;
}

function assertNoRemainingFields(value: Record<PropertyKey, never>): void {
  void value;
}
