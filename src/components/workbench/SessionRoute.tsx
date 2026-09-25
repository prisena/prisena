import {
  memo,
  useCallback,
  useLayoutEffect,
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
  inspectionRouteKey,
  overviewFileRoute
} from "../../workbench/inspectionRoute";
import { renderPluginRunPage } from "../../formats/frontend/pluginRunPresentation";
import { isPluginRunSnapshot } from "../../workbench/pluginRunSlot";
import { DeferredPlanPane } from "../plan/DeferredPlanPane";
import { RevisionLinkScope } from "../primitives/AccountGridPage";
import { QueryLoadingPage } from "../query/QueryLoadingPage";
import {
  QueryEditor,
} from "../query/QueryViews";
import { RevisionAccountPage } from "../revision/RevisionAccountPage";
import {
  ArrowAccountPage,
  QueryScanAccountPage,
  RunResultsPage,
  RunSummaryPage,
} from "../run/RunAccountPages";
import {
  useOpenReadersBusy,
  useWorkbenchActions,
  useWorkbenchPane,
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
  const { runningSessionId, scrollMemory } = useWorkbenchPane();
  const openReadersBusy = useOpenReadersBusy();
  const workspaceActions = useWorkbenchActions();
  const currentCapabilities = useFormatCapabilities();
  const formatCapabilities = session.producer
    ? currentCapabilities.forProvider(session.producer) : currentCapabilities;
  const lost = session.tab.presentation.state === "lost";
  // Only File evidence becomes inert; a Run Tab stays readable as delivered.
  const lostFileEvidence = lost && session.tab.kind === "file";
  const fileRenderKey = session.tab.kind === "file" && session.data.targetKind === "parquetFile"
    ? session.tab.sessionId : undefined;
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
      const query = formatCapabilities.projectQuery(session.data.targetKind);
      if (!formatActionIsRequestable(query)) return;
    }
    workspaceActions.navigate(session.tab.tabId, route);
  }, [
    formatCapabilities,
    lost,
    session.data.targetKind,
    session.tab.kind,
    session.tab.tabId,
    workspaceActions,
  ]);
  const key = `${session.tab.tabId}:${inspectionRouteKey(session.route)}:page`;
  const privatePage = session.route.root === "run" && session.route.page === "plugin"
    ? session.route : null;
  const heightMode = privatePage
    ? formatCapabilities.frontendModule(session.data.targetKind).pluginContributions?.query?.pages
      .find(page => page.key === privatePage.key)?.heightMode ?? "flow"
    : routeHeightMode(session.route);
  const pendingQuery = session.tab.kind === "file" ? session.tab.queryProgress : undefined;
  const LoadingStatus = pendingQuery
    ? formatCapabilities.frontendModule(session.data.targetKind).pluginContributions?.query?.renderLoading
    : undefined;
  const openRevision = useCallback(
    () => onNavigate({ root: "revision" }),
    [onNavigate],
  );

  return (
    <>
    <ScrollablePage memory={scrollMemory} memoryKey={key} heightMode={heightMode} hidden={Boolean(pendingQuery)}>
      {/* Where the identity bar's hash leads (ADR-0109). Declared once here,
        * beside the Route that owns navigation, rather than threaded through
        * the eight format modules that sit between it and `TargetHeader`. It
        * is inert on the routes that draw no identity bar — Query, the Run
        * pages, and the Revision page itself, which names the hash rather
        * than printing it as an address. */}
      {lost && session.tab.kind === "file" && <LostSessionBanner session={session} />}
      <div
        className={lostFileEvidence ? "session-lost__evidence" : undefined}
        aria-disabled={lostFileEvidence || undefined}
      >
      <RevisionLinkScope onOpen={openRevision}>
        <SessionRouteView
          session={session}
          formatCapabilities={formatCapabilities}
          scrollMemory={scrollMemory}
          // Native arbitrates Query start against Open dispatch at one Window
          // gate and *refuses* rather than queues, so this is a real wait with
          // a real cause. Carrying the cause rather than a bare boolean is what
          // stops the Run button from simply going dead with nothing to read.
          queryBlockedReason={lost
            ? t("workerAvailability.lostBody")
            : openReadersBusy
            ? t("query.blockedByOpen")
            : runningSessionId && runningSessionId !== session.tab.sessionId
              ? t("query.blockedByOtherRun")
              : null}
          onNavigate={onNavigate}
        />
      </RevisionLinkScope>
      </div>
    </ScrollablePage>
    {BUILD_QUERY && session.tab.kind === "file" && pendingQuery && (
      <QueryLoadingPage tab={session.tab} progress={pendingQuery}
        StatusContent={LoadingStatus}
        onCancel={session.actions.cancelQuery
          ? () => void session.actions.cancelQuery?.() : undefined} />
    )}
    </>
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
  useLayoutEffect(() => {
    if (ref.current && !hidden) ref.current.scrollTop = memory.read(memoryKey);
  }, [hidden, memory, memoryKey]);
  return (
    <div
      ref={ref}
      hidden={hidden}
      className={`session-page-scroll is-${heightMode}`}
      onScroll={(event) => { if (!hidden) memory.write(memoryKey, event.currentTarget.scrollTop); }}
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
 * guess was wrong. Only the two surfaces ADR-0075 exempts still fill, because
 * a code editor and a plan canvas are instruments rather than accounts and
 * both own their whole track.
 */
type RouteHeightMode = "flow" | "fill";

function routeHeightMode(route: InspectionRoute): RouteHeightMode {
  if (route.root === "query") return "fill";
  if (route.root === "run") return route.page === "plans" ? "fill" : "flow";
  return "flow";
}

function SessionRouteView({
  session,
  formatCapabilities,
  scrollMemory,
  queryBlockedReason = null,
  onNavigate,
}: {
  session: InspectionSessionBinding;
  formatCapabilities: FormatCapabilities;
  scrollMemory: WorkbenchScrollMemory;
  queryBlockedReason?: string | null;
  onNavigate(route: InspectionRoute): void;
}) {
  const { t } = useI18n();
  const { route, data, ui, actions, tab: sessionReference } = session;
  const tableKey = `${sessionReference.sessionId}:${inspectionRouteKey(route)}:table`;
  const tableScroll = scrollMemory.read(tableKey);
  const rememberTableScroll = (value: number) => scrollMemory.write(tableKey, value);
  // One page for all eight target kinds, so the branch is a root rather than a
  // per-format render (ADR-0109).
  if (route.root === "revision") return <RevisionAccountPage session={session} />;
  // A lost Session already explains itself in its banner and keeps its last
  // delivered evidence visible; only a live Session swaps an unavailable
  // Function's page for the Callability explanation (ADR-0145).
  const lost = session.tab.presentation.state === "lost";
  if (route.root === "query") {
    if (!BUILD_QUERY) return null;
    const query = formatCapabilities.projectQuery(data.targetKind);
    if (query.kind === "notProvided") {
      return <div className="empty-table format-function-unavailable" role="status"><p>{t("plugins.capabilityMissing")}</p></div>;
    }
    if (!lost && query.kind === "function" && !isRequestableCallability(query.callability)) {
      return <FormatFunctionUnavailable projection={query} />;
    }
    return (
      <QueryEditor
        sessionId={sessionReference.sessionId}
        query={null}
        sql={ui.queryDraft}
        running={ui.busy === "query"}
        disabled={Boolean(queryBlockedReason) || (ui.busy !== null && ui.busy !== "query")}
        blockedReason={queryBlockedReason}
        sourceName={sessionReference.sourceName}
        completionFields={queryCompletionFields(data, formatCapabilities)}
        error={ui.error}
        errorCategory={ui.errorCategory}
        unavailableReason={(
          data.targetKind === "paimonTable" || data.targetKind === "icebergTable"
        ) && data.overview?.query.status === "disabled"
          ? data.overview.query.reason
          : data.targetKind === "deltaTable"
            && data.overview?.capabilities.query !== "available"
            ? `Delta Query is ${data.overview?.capabilities.query ?? "unavailable"}.`
          : data.targetKind==="hudiTable"&&data.overview?.query.status==="disabled"?data.overview.query.reason
          : null}
        onSqlChange={actions.updateQueryDraft}
        onRun={actions.runQuery}
      />
    );
  }
  if (route.root === "run") {
    const snapshot = session.runSnapshot ?? null;
    if (snapshot && isPluginRunSnapshot(snapshot)) {
      if (route.page !== "plugin") throw new Error("Private Run must use its producing plugin page");
      return renderPluginRunPage(snapshot, route, session.tab.tabId, onNavigate);
    }
    if (route.page === "plugin") throw new Error("Legacy Run cannot use a private plugin page");
    const query = snapshot;
    const plugin = formatCapabilities.frontendModule(data.targetKind).pluginContributions;
    if (plugin && !plugin.query) throw new Error("The Session plugin has no Run contribution");
    // A shared-result Run offers every fixed page; only a private plugin Run
    // narrows its pages, and it returned above.
    if (route.page === "summary") {
      return <RunSummaryPage query={query} onNavigate={onNavigate} />;
    }
    if (route.page === "plans") {
      return <DeferredPlanPane query={query} height="fill" tabId={session.tab.tabId} />;
    }
    if (route.page === "query-scan-account") {
      return <QueryScanAccountPage query={query} />;
    }
    if (route.page === "results") {
      return <RunResultsPage query={query} />;
    }
    return <ArrowAccountPage query={query} />;
  }

  if (!lost && data.targetKind === route.file.kind) {
    const required = formatCapabilities.projectRoute(route.file).required;
    if (!isRequestableCallability(required.callability)) {
      return <FormatFunctionUnavailable projection={required} />;
    }
  }

  const frontendModule = formatCapabilities.frontendModule(route.file.kind);
  const modulePresentation = frontendModule.renderFile?.({
    session,
    route: route.file,
    capabilities: formatCapabilities,
    tableScroll,
    rememberTableScroll,
    onNavigate,
  });
  if (modulePresentation !== undefined) return modulePresentation;

  throw new Error(`Selected ${data.targetKind} frontend has no File renderer`);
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
  const producer = session.producer ?? session.data.overview?.worker;
  // Reopen may start the same provider's new epoch; retained reads keep the old epoch fence.
  const reopenCapabilities = producer
    ? formatCapabilities.forProvider({ workerGroupId: producer.workerGroupId })
    : formatCapabilities;
  const open = reopenCapabilities
    .projectRoute(overviewFileRoute(session.data.targetKind))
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


/** The column paths a target's query surface exposes, for SQL completion. */
function queryCompletionFields(data: InspectionSessionBinding["data"], capabilities: FormatCapabilities): string[] {
  const module = capabilities.frontendModule(data.targetKind);
  const moduleFields = module.queryCompletionFields?.(data);
  if (moduleFields !== undefined) return [...moduleFields];
  if (module.descriptor.pluginId) throw new Error("The Session plugin has no SQL completion projection");
  if (data.targetKind === "avroFile") {
    throw new Error("Selected Avro frontend has no SQL completion projection");
  }
  if (data.targetKind === "csvFile") {
    throw new Error("Selected CSV frontend has no SQL completion projection");
  }
  if (data.targetKind === "icebergTable") {
    throw new Error("Selected Iceberg frontend has no SQL completion projection");
  }
  if (data.targetKind === "paimonTable") {
    return data.overview?.fields.map((field) => field.name) ?? [];
  }
  return data.targetKind === "orcFile" ? data.schema?.items
    .map((field) => field.fieldName)
    .filter((name): name is string => Boolean(name)) ?? [] : [];
}
