import {
  memo,
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  type ReactNode,
} from "react";
import {
  BUILD_QUERY
} from "../../buildSelection";
import { pluginRenderPerformance } from "../../api/pluginRenderPerformance";
import {
  formatActionIsRequestable,
  formatFileRouteIsRequestable,
  isRequestableCallability,
  useFormatCapabilities,
  type FormatCapabilities,
  type ProjectedFormatFunction,
} from "../../formats/frontend";
import { useI18n } from "../../i18n";
import type {
  InspectionRoute,
  InspectionSessionBinding
} from "../../types";
import {
  overviewFileRoute
} from "../../workbench/inspectionRoute";
import { navigationScrollKey } from "../../workbench/navigationScroll";
import { useNavigationScroll } from "./useNavigationScroll";
import { DocumentFileView } from "../document/DocumentFileView";
import { DocumentWorkbenchReadsScope, type DocumentWorkbenchReads } from "../document/documentWorkbenchReads";
import { DeferredPlanPane } from "../plan/DeferredPlanPane";
import {
  QueryEditor,
} from "../query/QueryViews";
import { RunPage } from "../run/RunPage";
import { RevisionAccountPage } from "../revision/RevisionAccountPage";
import type { SqlCompletionSchema } from "../sql-editor/sqlCompletionModel";
import {
  ArrowAccountPage,
  RunResultsPage,
  RunSummaryPage,
} from "../run/RunAccountPages";
import {
  useOpenReadersBusy,
  useWorkbenchActions,
  useWorkbenchPane,
  useWorkbenchToolReveal,
  type WorkbenchScrollMemory,
} from "./WorkbenchProjectionContext";
import { formatCallabilityMessageKey } from "./workerAvailabilityCopy";
import { useWorkerAvailabilityPanel } from "./workerAvailabilityPanel";
import { sessionPresentationResetKey, WorkbenchSurfaceBoundary } from "./WorkbenchSurfaceBoundary";

/**
 * A lost Session admits no source-reading route. An immutable Run needs no
 * live Worker, so its Tab may still move between its own retained pages.
 */
export function lostSessionAllowsRoute(
  tabKind: InspectionSessionBinding["tab"]["kind"],
  route: InspectionRoute,
): boolean {
  return tabKind === "run" && route.root === "run";
}

export const SessionRoute = memo(function SessionRoute({
  session,
}: {
  session: InspectionSessionBinding;
}) {
  return (
    <WorkbenchSurfaceBoundary surface={session.tab.kind} resetKey={sessionPresentationResetKey(session)}>
      <SessionRouteContent session={session} />
    </WorkbenchSurfaceBoundary>
  );
});

function SessionRouteContent({ session }: { session: InspectionSessionBinding }) {
  const { t } = useI18n();
  const { scrollMemory } = useWorkbenchPane();
  const openReadersBusy = useOpenReadersBusy();
  const workspaceActions = useWorkbenchActions();
  const currentCapabilities = useFormatCapabilities();
  const formatCapabilities = session.producer
    ? currentCapabilities.forProvider(session.producer) : currentCapabilities;
  const lost = session.tab.presentation.state === "lost";
  // Only File evidence becomes inert; a Run Tab stays readable as delivered.
  const lostFileEvidence = lost && session.tab.kind === "file";
  const fileRenderKey = session.tab.kind === "file" ? session.tab.sessionId : undefined;
  useLayoutEffect(() => fileRenderKey
    ? pluginRenderPerformance.committed(fileRenderKey) : undefined, [fileRenderKey]);
  const onNavigate = useCallback((route: InspectionRoute) => {
    // A lost Session keeps its last delivered evidence but no route action:
    // Reopen is the only way forward (ADR-0145). A delivered Run is the
    // exception: moving between its own retained pages reads no source.
    if (lost && !lostSessionAllowsRoute(session.tab.kind, route)) return;
    if (
      route.root === "file"
      && !formatFileRouteIsRequestable(formatCapabilities, route.file)
    ) return;
    if (route.root === "query") {
      if (!BUILD_QUERY) return;
      const query = formatCapabilities.projectQuery(session.tab.targetKind);
      if (!formatActionIsRequestable(query)) return;
    }
    workspaceActions.navigate(session.tab.tabId, route);
  }, [
    formatCapabilities,
    lost,
    session.tab.targetKind,
    session.tab.kind,
    session.tab.tabId,
    workspaceActions,
  ]);
  const key = navigationScrollKey(session.tab);
  const heightMode = routeHeightMode(session.route, session.runExecution?.state);
  // The Workbench's reads beside a document page's own (ADR-0156): Query
  // where this Tab can query its file now — as the navigation offers it —
  // and the Tools a page shows, which ask the Dock to show them.
  const revealTool = useWorkbenchToolReveal();
  const queryOffered = BUILD_QUERY && !lost && session.tab.kind === "file"
    && formatActionIsRequestable(formatCapabilities.projectQuery(session.tab.targetKind));
  // The page's Bytes page is a place under the page (ADR-0178).
  const pageRoute = session.route.root === "file" && session.route.file.view === undefined
    ? session.route.file : null;
  const workbenchReads = useMemo((): DocumentWorkbenchReads => ({
    openQuery: queryOffered ? () => onNavigate({ root: "query" }) : null,
    showProperties: revealTool !== null && session.tab.kind === "file" ? () => revealTool("properties") : null,
    showPhysicalEntries: revealTool !== null && session.tab.kind === "file" ? () => revealTool("physicalEntries") : null,
    openBytes: !lost && session.tab.kind === "file" && pageRoute !== null
      ? () => onNavigate({ root: "file", file: { ...pageRoute, view: "bytes" } }) : null,
    showSelectedBytes: revealTool !== null && session.tab.kind === "file" ? () => revealTool("selectedBytes") : null,
  }), [lost, onNavigate, pageRoute, queryOffered, revealTool, session.tab.kind]);
  return (
    <ScrollablePage memory={scrollMemory} memoryKey={key} heightMode={heightMode}>
      {lost && session.tab.kind === "file" && <LostSessionBanner session={session} />}
      <div
        className={lostFileEvidence ? "session-lost__evidence" : undefined}
        aria-disabled={lostFileEvidence || undefined}
      >
        <DocumentWorkbenchReadsScope reads={workbenchReads}>
          <SessionRouteView
            session={session}
            formatCapabilities={formatCapabilities}
            // A conflicting Open or lost producer blocks this Session's Query.
            // A Query in another Session does not occupy this plugin's UI lane.
            queryBlockedReason={lost
              ? t("workerAvailability.lostBody")
              : openReadersBusy
              ? t("query.blockedByOpen")
              : null}
            onNavigate={onNavigate}
          />
        </DocumentWorkbenchReadsScope>
      </div>
    </ScrollablePage>
  );
}

function ScrollablePage({
  memory,
  memoryKey,
  heightMode,
  children,
  hidden = false,
}: {
  memory: WorkbenchScrollMemory;
  memoryKey: string;
  heightMode: RouteHeightMode;
  children: ReactNode;
  hidden?: boolean;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useNavigationScroll(ref, memory, memoryKey, hidden);
  return (
    <div
      ref={ref}
      hidden={hidden}
      className={`session-page-scroll is-${heightMode}`}
    >
      <div className={`session-page-content is-${heightMode}`}>{children}</div>
    </div>
  );
}

/**
 * Whether a route hands its body a definite height to measure against.
 *
 * Every File and Run page is an Account Grid now, and an Account Grid flows:
 * a collection measures against its own card, which is what replaced the
 * per-format oracle this used to be — 110 lines that guessed which single
 * table on each route wanted to fill, and rendered it at zero height when the
 * guess was wrong. The surfaces exempt from the grid still fill, because a
 * code editor, a plan canvas and a byte browser are instruments rather than
 * accounts and each owns its whole track: Query and Plan (ADR-0075), and a
 * page's Bytes page, whose grid scrolls inside the pane while the page does
 * not (ADR-0178).
 */
type RouteHeightMode = "flow" | "fill";

function routeHeightMode(route: InspectionRoute, runState?: string): RouteHeightMode {
  if (route.root === "query") return "fill";
  // A Run page without evidence yet, or whose Run ended without any, flows
  // and scrolls, so its own actions stay reachable.
  if (route.root === "run") return route.page === "plans" && runState === "succeeded" ? "fill" : "flow";
  if (route.root === "file" && route.file.view === "bytes") return "fill";
  return "flow";
}

function SessionRouteView({
  session,
  formatCapabilities,
  queryBlockedReason = null,
  onNavigate,
}: {
  session: InspectionSessionBinding;
  formatCapabilities: FormatCapabilities;
  queryBlockedReason?: string | null;
  onNavigate(route: InspectionRoute): void;
}) {
  const { t } = useI18n();
  const { route, ui, actions, tab: sessionReference } = session;
  const workspaceActions = useWorkbenchActions();
  const targetKind = sessionReference.targetKind;
  // One page for every target kind, so the branch is a root rather than a
  // per-format render (ADR-0109).
  if (route.root === "revision") return <RevisionAccountPage session={session} />;
  // A lost Session already explains itself in its banner and keeps its last
  // delivered evidence visible; only a live Session swaps an unavailable
  // Function's page for the Callability explanation (ADR-0145).
  const lost = session.tab.presentation.state === "lost";
  if (route.root === "query") {
    if (!BUILD_QUERY) return null;
    const query = formatCapabilities.projectQuery(targetKind);
    if (query.kind === "notProvided") {
      return <div className="empty-table format-function-unavailable" role="status"><p>{t("plugins.capabilityMissing")}</p></div>;
    }
    if (!lost && query.kind === "function" && !isRequestableCallability(query.callability)) {
      return <FormatFunctionUnavailable projection={query} />;
    }
    return (
      <QueryEditor
        sessionId={sessionReference.sessionId}
        sql={ui.queryDraft}
        query={session.query}
        disabled={Boolean(queryBlockedReason) || (ui.busy !== null && ui.busy !== "query")}
        blockedReason={queryBlockedReason}
        sourceName={sessionReference.sourceName}
        completion={queryCompletion(session, formatCapabilities)}
        error={ui.error}
        errorCategory={ui.errorCategory}
        onSqlChange={actions.updateQueryDraft}
        onRun={actions.runQuery}
        onCancel={actions.cancelQuery ? () => void actions.cancelQuery?.() : undefined}
        onRuntimeMetrics={actions.setRuntimeMetrics}
        onGoToRun={actions.goToRun}
        onUseRunSql={actions.useRunSql ? (runId) => actions.useRunSql?.(runId) : undefined}
        onCloseRunTabs={workspaceActions.closeRunTabs}
      />
    );
  }
  if (route.root === "run") {
    const execution = session.runExecution ?? null;
    if (!execution) return null;
    return (
      <RunPage session={session} execution={execution}>
        <RunEvidencePage session={session} route={route} onNavigate={onNavigate} />
      </RunPage>
    );
  }

  if (!lost) {
    const required = formatCapabilities.projectRoute(route.file).required;
    if (!isRequestableCallability(required.callability)) {
      return <FormatFunctionUnavailable projection={required} />;
    }
  }

  // Every plugin's File Routes are pages of its Inspection Document.
  return <DocumentFileView session={session} route={route.file} />;
}

/**
 * A succeeded Run's evidence pages. One Run presentation for every plugin
 * (ADR-0155): the pages a Run offers follow from its own evidence, never
 * from its producer.
 */
function RunEvidencePage({ session, route, onNavigate }: {
  session: InspectionSessionBinding;
  route: Extract<InspectionRoute, { root: "run" }>;
  onNavigate(route: InspectionRoute): void;
}) {
  const query = session.runSnapshot ?? null;
  const offered = session.runPages ?? [];
  if (route.page === "summary") {
    return <RunSummaryPage query={query} onNavigate={onNavigate}
      canNavigate={(page) => offered.includes(page)} />;
  }
  if (route.page === "plans") {
    return <DeferredPlanPane query={query} height="fill" tabId={session.tab.tabId} />;
  }
  if (route.page === "results") {
    return <RunResultsPage query={query} />;
  }
  return <ArrowAccountPage query={query} />;
}

/**
 * The lost-state banner of a File Tab whose Worker epoch ended (ADR-0145).
 * The evidence below it stays visible as last delivered; every route action
 * is disabled; Reopen is requestable only once the format's Open Function can
 * take a request, and never restarts the Worker itself.
 */
function LostSessionBanner({ session }: { session: InspectionSessionBinding }) {
  const { t } = useI18n();
  const panel = useWorkerAvailabilityPanel();
  const workspaceActions = useWorkbenchActions();
  const formatCapabilities = useFormatCapabilities();
  const presentation = session.tab.presentation;
  if (presentation.state !== "lost") return null;
  const producer = session.producer ?? session.document.overview.worker;
  // Reopen may start the same provider's new epoch; retained reads keep the old epoch fence.
  const reopenCapabilities = producer
    ? formatCapabilities.forProvider({ workerGroupId: producer.workerGroupId })
    : formatCapabilities;
  const open = reopenCapabilities
    .projectRoute(overviewFileRoute(session.tab.targetKind))
    .required.callability;
  const reopenable = isRequestableCallability(open);
  const waits = reopenable && open.workerStatus !== "ready";
  const reportKey = session.tab.resourceReport === "lastReported"
    ? "workerAvailability.resourceReportLastReported"
    : session.tab.resourceReport === "current"
      ? "workerAvailability.resourceReportCurrent"
      : "workerAvailability.resourceReportNotReported";
  const titleId = `session-lost-${session.tab.tabId}`;
  return (
    <section
      className="session-lost"
      role="status"
      aria-labelledby={titleId}
      data-entry-reference={presentation.entryReference}
      data-epoch-reference={presentation.epochReference}
    >
      <h2 id={titleId} className="session-lost__title">{t("workerAvailability.lostTitle")}</h2>
      <p className="session-lost__body">{t("workerAvailability.lostBody")}</p>
      <p className="session-lost__body">{t("workerAvailability.lostRunsKept")}</p>
      <dl className="session-lost__facts">
        <dt>{t("workerAvailability.lostEvidenceLabel")}</dt>
        <dd>{session.tab.sourceRevision}</dd>
        <dt>{t("workerAvailability.resourceReportLabel")}</dt>
        <dd data-resource-report={session.tab.resourceReport}>{t(reportKey)}</dd>
      </dl>
      <div className="session-lost__actions">
        <button
          type="button"
          className="session-lost__reopen"
          aria-disabled={!reopenable || undefined}
          data-reopen={reopenable ? (waits ? "waits" : "ready") : "blocked"}
          onClick={() => {
            if (reopenable) void workspaceActions.reopenLostSession(session.tab.tabId);
            else panel.open(presentation.entryReference);
          }}
        >
          {t("workerAvailability.reopen")}
        </button>
        <button
          type="button"
          className="session-lost__status"
          onClick={() => panel.open(presentation.entryReference)}
        >
          {t("workerAvailability.showStatus")}
        </button>
        <span className="session-lost__hint">
          {reopenable
            ? waits ? t("workerAvailability.reopenWaits") : null
            : t("workerAvailability.reopenBlocked")}
        </span>
      </div>
    </section>
  );
}

/**
 * A declared Function whose Worker cannot take a request right now. The page
 * stays visible, explains the live directory state and links the one shared
 * Worker Availability surface; it never dispatches and never restarts a Worker.
 */
function FormatFunctionUnavailable({
  projection,
}: {
  projection: ProjectedFormatFunction;
}) {
  const { t } = useI18n();
  const panel = useWorkerAvailabilityPanel();
  const callability = projection.callability;
  const state = callability.state === "unavailable" ? callability.reason : callability.state;
  return (
    <div
      className="empty-table format-function-unavailable"
      role="status"
      data-format-function-id={projection.functionId}
      data-callability={state}
    >
      <p>{t(formatCallabilityMessageKey(callability))}</p>
      {callability.state === "unavailable" && (
        <button
          type="button"
          className="format-function-unavailable__status"
          onClick={() => panel.open(callability.entryReference)}
        >
          {t("workerAvailability.showStatus")}
        </button>
      )}
    </div>
  );
}


/**
 * What the SQL editor completes: `data`'s fields from the producer's own Query
 * defaults, and the tables its Open stated beside `data`.
 */
function queryCompletion(session: InspectionSessionBinding, capabilities: FormatCapabilities): SqlCompletionSchema {
  const query = capabilities.frontendModule(session.tab.targetKind).query;
  return {
    fields: query ? [...query.queryCompletionFields(session.document)] : [],
    tables: session.document.overview.queryTables ?? [],
  };
}
