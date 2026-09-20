import {
  memo,
  useCallback,
  useLayoutEffect,
  useRef,
  type ReactNode,
} from "react";
import { useI18n } from "../../i18n";
import {
  BUILD_FORMAT_AVRO, BUILD_FORMAT_CSV, BUILD_FORMAT_DELTA, BUILD_FORMAT_HUDI,
  BUILD_FORMAT_ICEBERG, BUILD_FORMAT_ORC, BUILD_FORMAT_PAIMON, BUILD_FORMAT_PARQUET,
  BUILD_QUERY, isBuiltInspectionFormat,
} from "../../buildSelection";
import { AccountCard } from "../primitives/AccountCard";
import type {
  IcebergFileIdentityItem,
  AvroFileRoute,
  InspectionRoute,
  InspectionPageDetailState,
  InspectionSessionBinding,
  IcebergInspectorActions,
  IcebergInspectorData,
  IcebergTableRoute,
  DeltaInspectorActions,
  DeltaInspectorData,
  DeltaTableRoute,
  HudiInspectorActions,
  HudiInspectorData,
  HudiTableRoute,
  AvroFileEvidence,
  AvroInspectorActions,
  AvroInspectorData,
  CsvFileRoute,
  CsvInspectorActions,
  CsvInspectorData,
  OrcFileEvidence,
  OrcFileRoute,
  OrcInspectorActions,
  OrcInspectorData,
  PaimonAccountDrills,
  PaimonCurrentRevisionSectionKey,
  PaimonInspectorActions,
  PaimonInspectorData,
  PaimonDataFileIdentityItem,
  PaimonTableRoute,
  ParquetFileOverview,
  ParquetFileRoute,
  ParquetInspectorData,
  ParquetPage,
  InspectionPreviewScope,
  QueryResult,
  RunRoutePage,
} from "../../types";
import {
  addressedParquetPage,
  addressedParquetSubjectKey,
  avroRoute,
  icebergRoute,
  deltaRoute,
  hudiRoute,
  inspectionRouteKey,
  overviewFileRoute,
  orcRoute,
  paimonAccountRequestForPage,
  paimonAccountRequestForRoute,
  paimonIndexLabelForRoute,
  paimonPartitionLabelForRoute,
  paimonRouteMatchesAccountPage,
  paimonRoute,
  parquetRoute,
  parquetRoutePage,
  routeForPaimonBucketCoordinate,
  routeForPaimonChangelogEntry,
  routeForPaimonCurrentRevisionSection,
  routeForPaimonDataFileIdentity,
  routeForPaimonDeletionVector,
  routeForPaimonIndexEntry,
  routeForPaimonManifestEntry,
  routeForPaimonManifestOccurrence,
  routeForPaimonPartition,
  routeToParquetLevel,
} from "../../workbench/inspectionRoute";
import {
  formatPaimonPartitionValues,
  paimonAccountPageFailureForCollection,
  paimonAccountPageReadForCollection,
  paimonAccountPageLimit,
} from "../../workbench/paimonCurrentRevisionState";
import { paimonDataFileRevealPathForRoute } from "../paimon/paimonInformationArchitecture";
import { usePaimonQuickLookPicture } from "../paimon/PaimonQuickLookPicture";
import {
  parquetPageCollectionKey,
  parquetFilePreviewScope,
  inspectionPreviewScopeForRoute,
} from "../../workbench/previewScope";
import {
  ParquetStructureView,
  type ParquetArenaReads,
} from "../parquet/ParquetAccountPages";
import { parquetQuickLookRoute } from "../parquet/quickLookParquet";
import {
  avroIdentityLabel,
  avroQuickLookRoute,
  avroQuickLookSubject,
} from "../avro/quickLookAvro";
import { csvQuickLookSubject } from "../csv/quickLookCsv";
import { deltaQuickLookSubject } from "../delta/quickLookDelta";
import { hudiQuickLookSubject } from "../hudi/quickLookHudi";
import { icebergQuickLookSubject } from "../iceberg/quickLookIceberg";
import {
  orcIdentityLabel,
  orcQuickLookRoute,
  orcQuickLookSubject,
} from "../orc/quickLookOrc";
import { useQuickLookPicture } from "../quicklook/useQuickLookPicture";
import {
  readCoverage,
  type AccountClaim,
  type AccountRead,
} from "../primitives/accountEvidence";
import {
  QueryEditor,
} from "../query/QueryViews";
import { QueryLoadingPage } from "../query/QueryLoadingPage";
import { DataActionButton } from "../primitives/DataActionButton";
import { RevisionLinkScope, RouteActionScope } from "../primitives/AccountGridPage";
import { RevisionAccountPage } from "../revision/RevisionAccountPage";
import { SqlHighlightedCode, sqlCompletionFields } from "../sql-editor/SqlEditor";
import {
  ColumnChunkDetails,
  matchingParquetPageDetailState,
  ParquetPageDetailEvidence,
  ParquetPageDetails,
  RowGroupDetails,
} from "../parquet/ParquetDetailInspector";
import { ParquetPageTable } from "../parquet/ParquetPageViews";
import {
  PaimonOverviewPanel,
  PaimonSchemaTable,
  PaimonSnapshotPanel,
  type PaimonOverviewRevisionDestination,
} from "../paimon/PaimonStructureViews";
import {
  OrcFileAccounts,
  OrcStoredPayloadView,
  OrcStructureView,
  orcFileEvidenceClaims,
} from "../orc/OrcStructureViews";
import {
  AvroFileAccounts,
  AvroStoredPayloadView,
  AvroStructureView,
  avroFileEvidenceClaims,
} from "../avro/AvroStructureViews";
import { CsvStructureView } from "../csv/CsvStructureViews";
import {
  PaimonAbsentSubjectPage,
  PaimonAccountPageView,
  PaimonCapabilitiesView,
  PaimonCurrentRevisionView,
  PaimonDataFileIdentityPanel,
  PaimonRawValueWindowView,
  paimonDataFileClaims,
} from "../paimon/PaimonCurrentRevisionViews";
import {
  IcebergAccountRoutePage,
  IcebergFileIdentityPage,
  icebergMemberClaims,
  IcebergOverviewPage,
} from "../iceberg/IcebergStructureViews";
import { DeltaAccountRoutePage, DeltaActiveFilePage, deltaMemberClaims, DeltaOverviewPage } from "../delta/DeltaStructureViews";
import { HudiActiveBaseFilePage, hudiMemberClaims, HudiOverviewPage, HudiRoutePage } from "../hudi/HudiStructureViews";
import type { ViewportHeight } from "../table/VirtualTable";
import { PlanPane } from "../plan/PlanPane";
import {
  ArrowAccountPage,
  QueryScanAccountPage,
  RunResultsPage,
  RunSummaryPage,
} from "../run/RunAccountPages";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";
import {
  useWorkbenchActions,
  useOpenReadersBusy,
  useWorkbenchPane,
  type WorkbenchScrollMemory,
} from "./WorkbenchProjectionContext";
import {
  formatFileRouteIsRequestable,
  projectPaimonAvroBlockDetail,
  projectPaimonOrcStreamIntrospect,
  projectPaimonParquetPageIntrospect,
  projectPaimonPreview,
  projectPaimonQuickLook,
  projectParquetPageIntrospect,
  projectParquetPreview,
  projectParquetQuickLook,
  resolvePaimonChildFormat,
  formatActionIsRequestable,
  formatFunctionIsRequestable,
  isRequestableCallability,
  useFormatCapabilities,
  type FormatCapabilities,
  type FormatNativeActionProjection,
  type ProjectedFormatFunction,
} from "../../formats/frontend";
import { useWorkerAvailabilityPanel } from "./workerAvailabilityPanel";
import { formatCallabilityMessageKey } from "./workerAvailabilityCopy";

export const SessionRoute = memo(function SessionRoute({
  session,
}: {
  session: InspectionSessionBinding;
}) {
  const { t } = useI18n();
  const { runningSessionId, scrollMemory } = useWorkbenchPane();
  const openReadersBusy = useOpenReadersBusy();
  const workspaceActions = useWorkbenchActions();
  const formatCapabilities = useFormatCapabilities();
  const lost = session.tab.presentation.state === "lost";
  const onNavigate = useCallback((route: InspectionRoute) => {
    // A lost Session keeps its last delivered evidence but no route action:
    // Reopen is the only way forward (ADR-0145).
    if (lost) return;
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
    session.tab.tabId,
    workspaceActions,
  ]);
  const key = `${session.tab.tabId}:${inspectionRouteKey(session.route)}:page`;
  const heightMode = routeHeightMode(session.route);
  const pendingQuery = session.tab.kind === "file" ? session.tab.queryProgress : undefined;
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
        className={lost ? "session-lost__evidence" : undefined}
        aria-disabled={lost || undefined}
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
      <QueryLoadingPage tab={session.tab} progress={pendingQuery} />
    )}
    </>
  );
});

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

/**
 * Which busy tokens are a structure read, so the accounts waiting on one can
 * declare `pending` instead of a bound they never reached.
 *
 * This used to answer a different question — which reads replace the route
 * body — and the answer was every one of them: an in-flight read took the
 * whole page away, identity band and all. That was defensible while a waiting
 * arena could only render an empty table, and wrong from the moment cards
 * began declaring their own coverage, which is why ADR-0075 states that the
 * identity bar and boundary never vanish during hydration. Preview and Query
 * never qualified either way: both own surfaces that report their own
 * progress. `opening` is absent because it is a Workspace state that no
 * Session projection reports — before a Session exists there is no page to put
 * a pending card on, and the Workbench shows its own open-attempt status.
 */
function structureReadInFlight(
  busy: InspectionSessionBinding["ui"]["busy"],
): boolean {
  switch (busy) {
    case "row-groups":
    case "columns":
    case "pages":
    case "manifests":
      return true;
    default:
      return false;
  }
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
        completionFields={queryCompletionFields(data)}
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
    if (route.page === "summary") {
      return <RunSummaryPage query={data.query} onNavigate={onNavigate} />;
    }
    if (route.page === "plans") {
      return <PlanPane query={data.query} height="fill" tabId={session.tab.tabId} />;
    }
    if (route.page === "query-scan-account") {
      return <QueryScanAccountPage query={data.query} />;
    }
    if (route.page === "results") {
      return <RunResultsPage query={data.query} />;
    }
    return <ArrowAccountPage query={data.query} />;
  }

  if (!lost && data.targetKind === route.file.kind) {
    const required = formatCapabilities.projectRoute(route.file).required;
    if (!isRequestableCallability(required.callability)) {
      return <FormatFunctionUnavailable projection={required} />;
    }
  }

  if (BUILD_FORMAT_PAIMON && data.targetKind === "paimonTable" && actions.targetKind === "paimonTable") {
    return (
      <PaimonRouteView
        session={session}
        formatCapabilities={formatCapabilities}
        data={data}
        actions={actions}
        tableScroll={tableScroll}
        rememberTableScroll={rememberTableScroll}
        onNavigate={onNavigate}
      />
    );
  }
  if (
    BUILD_FORMAT_ICEBERG
    && data.targetKind === "icebergTable"
    && actions.targetKind === "icebergTable"
    && route.file.kind === "icebergTable"
  ) {
    return (
      <IcebergRouteView
        session={session}
        data={data}
        actions={actions}
        route={route.file.page}
        tableScroll={tableScroll}
        rememberTableScroll={rememberTableScroll}
        onNavigate={onNavigate}
      />
    );
  }
  if (BUILD_FORMAT_DELTA && data.targetKind === "deltaTable" && actions.targetKind === "deltaTable" && route.file.kind === "deltaTable") {
    return <DeltaRouteView session={session} data={data} actions={actions} route={route.file.page} tableScroll={tableScroll} rememberTableScroll={rememberTableScroll} onNavigate={onNavigate} />;
  }
  if(BUILD_FORMAT_HUDI&&data.targetKind==="hudiTable"&&actions.targetKind==="hudiTable"&&route.file.kind==="hudiTable")return <HudiRouteView session={session} data={data} actions={actions} route={route.file.page} tableScroll={tableScroll} rememberTableScroll={rememberTableScroll} onNavigate={onNavigate}/>;
  if (
    BUILD_FORMAT_ORC
    && data.targetKind === "orcFile"
    && actions.targetKind === "orcFile"
    && route.file.kind === "orcFile"
  ) {
    return (
      <OrcRouteView
        ui={ui}
        data={data}
        actions={actions}
        route={route.file.page}
        tableScroll={tableScroll}
        rememberTableScroll={rememberTableScroll}
        onNavigate={onNavigate}
      />
    );
  }
  if (
    BUILD_FORMAT_AVRO
    && data.targetKind === "avroFile"
    && actions.targetKind === "avroFile"
    && route.file.kind === "avroFile"
  ) {
    return (
      <AvroRouteView
        ui={ui}
        data={data}
        actions={actions}
        route={route.file.page}
        tableScroll={tableScroll}
        rememberTableScroll={rememberTableScroll}
        onNavigate={onNavigate}
      />
    );
  }
  if (
    BUILD_FORMAT_CSV
    && data.targetKind === "csvFile"
    && actions.targetKind === "csvFile"
    && route.file.kind === "csvFile"
  ) {
    return (
      <CsvRouteView ui={ui} data={data} actions={actions} route={route.file.page} />
    );
  }
  if (!BUILD_FORMAT_PARQUET || data.targetKind !== "parquetFile" || actions.targetKind !== "parquetFile") return null;
  const page = parquetRoutePage(route.file);
  if (!page) return null;
  const subjectKey = addressedParquetSubjectKey(route);
  if (!subjectKey) return null;
  const previewScope = page.page === "page-stored-payload"
    ? null
    : parquetFilePreviewScope(page);
  const pageIntrospectAdmission = projectParquetPageIntrospect(
    formatCapabilities,
    page,
  );
  const canOpenParquetRoute = (destination: ParquetFileRoute) => (
    formatFileRouteIsRequestable(formatCapabilities, parquetRoute(destination))
  );
  const schemaAvailable = canOpenParquetRoute({ page: "schema" });
  const rowGroupsAvailable = canOpenParquetRoute({ page: "row-groups" });
  // Composition belongs to the format module, the way it does for every other
  // format: this branch owns only the Route vocabulary — which level is
  // addressed, and where each drill leads.
  const routeContent = (
    <ParquetStructureView
      data={data}
      route={page}
      actions={actions}
      ownerKey={session.tab.tabId}
      subjectKey={subjectKey}
      quickLookExpanded={ui.quickLookExpanded}
      quickLookHover={ui.quickLookHover}
      quickLookAvailable={formatActionIsPresented(projectParquetQuickLook(
        formatCapabilities,
        page,
      ))}
      canOpenRoute={canOpenParquetRoute}
      onOpenQuickLookIdentity={(identity) => {
        const level = parquetQuickLookRoute(identity);
        if (level) onNavigate({ root: "file", file: parquetRoute(level) });
      }}
      reads={parquetArenaReads(ui, actions, page)}
      scrollTop={tableScroll}
      onScrollTopChange={rememberTableScroll}
      onOpenSchema={schemaAvailable ? () => onNavigate({
        root: "file",
        file: parquetRoute({ page: "schema" }),
      }) : undefined}
      onOpenRowGroups={rowGroupsAvailable ? () => onNavigate({
        root: "file",
        file: parquetRoute({ page: "row-groups" }),
      }) : undefined}
      onOpenSchemaField={schemaAvailable ? (fieldId) => onNavigate({
        root: "file",
        file: parquetRoute({ page: "schema-field", fieldId }),
      }) : undefined}
      onOpenStoredPayload={page.page === "page"
        && formatActionIsPresented(pageIntrospectAdmission)
        ? () => onNavigate(routeToParquetLevel(route, {
            page: "page-stored-payload",
            rowGroup: page.rowGroup,
            column: page.column,
            parquetPage: page.parquetPage,
          }))
        : undefined}
    />
  );

  // Every Parquet level has readable rows, so the scope is never absent here.
  if (!previewScope) return routeContent;
  return (
    <StructureRoutePage
      scope={previewScope}
      ui={ui}
      actions={actions}
      previewAdmission={projectParquetPreview(formatCapabilities, page)}
      introspect={page.page === "page"
        ? {
            admission: pageIntrospectAdmission,
            busy: pageDetailIsLoading(
              data.pageDetail,
              subjectKey,
              page.rowGroup,
              page.column,
              page.parquetPage,
            ),
            onInvoke: () => void actions.loadParquetPageDetail(
              page.rowGroup,
              page.column,
              page.parquetPage,
            ),
          }
        : undefined}
    >
      {routeContent}
    </StructureRoutePage>
  );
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
  const open = formatCapabilities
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


/**
 * ORC's own chain: overview, schema, stripes, one stripe, one column, one
 * stream and its two leaves.
 *
 * A component of its own rather than a branch of `SessionRouteView`, for the
 * reason `PaimonRouteView` is one: the picture is built by a hook, and a hook
 * inside a branch that several earlier `return`s can skip is a hook called
 * conditionally (ADR-0087).
 */
function OrcRouteView({
  ui,
  data,
  actions,
  route,
  tableScroll,
  rememberTableScroll,
  onNavigate,
}: {
  ui: InspectionSessionBinding["ui"];
  data: OrcInspectorData;
  actions: OrcInspectorActions;
  route: OrcFileRoute;
  tableScroll: number;
  rememberTableScroll(value: number): void;
  onNavigate(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();
  // Above the Route branches, because the stored-payload one returns early and
  // a picture composed after it would be a hook called conditionally. The pages
  // that state no picture simply drop it.
  const picture = useQuickLookPicture({
    subject: orcQuickLookSubject(route),
    quickLook: data.quickLook,
    actions,
    expanded: ui.quickLookExpanded,
    hoverKey: ui.quickLookHover,
    onDrill: (identity) => {
      const level = orcQuickLookRoute(identity);
      if (level) onNavigate({ root: "file", file: orcRoute(level) });
    },
    identityLabel: (identity) => orcIdentityLabel(identity, t, formats),
  });
  if (route.page === "stream-stored-payload") {
    return <OrcStoredPayloadView data={data} stripe={route.stripe} stream={route.stream} />;
  }
  return (
    <StructureRoutePage scope={{ kind: "file" }} ui={ui} actions={actions}>
      <OrcStructureView
        data={data}
        read={sessionStructureRead(ui)}
        actions={actions}
        route={route}
        picture={picture}
        scrollTop={tableScroll}
        onScrollTopChange={rememberTableScroll}
        onOpenSchema={() => onNavigate({
          root: "file",
          file: orcRoute({ page: "schema" }),
        })}
        onOpenStripes={() => onNavigate({
          root: "file",
          file: orcRoute({ page: "stripes" }),
        })}
        onOpenStoredPayload={route.page === "stream"
          ? () => onNavigate({
              root: "file",
              file: orcRoute({
                page: "stream-stored-payload",
                stripe: route.stripe,
                stream: route.stream,
              }),
            })
          : undefined}
        onOpenStripeStreams={route.page === "stripe"
          ? () => onNavigate({
              root: "file",
              file: orcRoute({ page: "stripe-streams", stripe: route.stripe }),
            })
          : undefined}
        onOpenStreamEntries={route.page === "stream"
          ? (family) => onNavigate({
              root: "file",
              file: orcRoute({
                page: "stream-entries",
                stripe: route.stripe,
                stream: route.stream,
                family,
              }),
            })
          : undefined}
      />
    </StructureRoutePage>
  );
}

/** Avro's own chain: overview, header, schema, blocks, one block. See `OrcRouteView`. */
function AvroRouteView({
  ui,
  data,
  actions,
  route,
  tableScroll,
  rememberTableScroll,
  onNavigate,
}: {
  ui: InspectionSessionBinding["ui"];
  data: AvroInspectorData;
  actions: AvroInspectorActions;
  route: AvroFileRoute;
  tableScroll: number;
  rememberTableScroll(value: number): void;
  onNavigate(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();
  const picture = useQuickLookPicture({
    subject: avroQuickLookSubject(route),
    quickLook: data.quickLook,
    actions,
    expanded: ui.quickLookExpanded,
    hoverKey: ui.quickLookHover,
    onDrill: (identity) => {
      const level = avroQuickLookRoute(identity);
      if (level) onNavigate({ root: "file", file: avroRoute(level) });
    },
    identityLabel: (identity) => avroIdentityLabel(identity, t, formats),
  });
  if (route.page === "block-stored-payload") {
    return <AvroStoredPayloadView data={data} block={route.block} />;
  }
  return (
    <StructureRoutePage scope={{ kind: "file" }} ui={ui} actions={actions}>
      <AvroStructureView
        data={data}
        read={sessionStructureRead(ui)}
        actions={actions}
        route={route}
        picture={picture}
        scrollTop={tableScroll}
        onScrollTopChange={rememberTableScroll}
        onOpenSchema={() => onNavigate({
          root: "file",
          file: avroRoute({ page: "schema" }),
        })}
        onOpenBlocks={() => onNavigate({
          root: "file",
          file: avroRoute({ page: "blocks" }),
        })}
        onOpenStoredPayload={route.page === "block"
          ? () => onNavigate({
              root: "file",
              file: avroRoute({ page: "block-stored-payload", block: route.block }),
            })
          : undefined}
        onSchemaPageChange={actions.loadAvroSchemaPage}
        onBlockPageChange={actions.loadAvroBlockPage}
      />
    </StructureRoutePage>
  );
}

/**
 * CSV's two pages.
 *
 * Its picture opens nothing — `csv-standard-v1` declares no node beneath the
 * file — so the host is given no drill and the card states the absence.
 */
function CsvRouteView({
  ui,
  data,
  actions,
  route,
}: {
  ui: InspectionSessionBinding["ui"];
  data: CsvInspectorData;
  actions: CsvInspectorActions;
  route: CsvFileRoute;
}) {
  const picture = useQuickLookPicture({
    subject: csvQuickLookSubject(route),
    quickLook: data.quickLook,
    actions,
    expanded: ui.quickLookExpanded,
    hoverKey: ui.quickLookHover,
  });
  return (
    <StructureRoutePage scope={{ kind: "file" }} ui={ui} actions={actions}>
      <CsvStructureView data={data} route={route} picture={picture} />
    </StructureRoutePage>
  );
}

function HudiRouteView({ session, data, actions, route, tableScroll, rememberTableScroll, onNavigate }: {
  session: InspectionSessionBinding;
  data: HudiInspectorData;
  actions: HudiInspectorActions;
  route: HudiTableRoute;
  tableScroll: number;
  rememberTableScroll(value: number): void;
  onNavigate(route: InspectionRoute): void;
}) {
    const { formats, t } = useI18n();
  // Above the Route branches, for the reason `IcebergRouteView` builds its
  // picture there: the branches below return early, and a member file draws the
  // Parquet picture `ParquetStructureView` composes rather than a second one.
  const asked = hudiQuickLookSubject(route);
  const picture = useQuickLookPicture({
    subject: asked && asked.fileReference === undefined ? asked.subject : null,
    quickLook: data.quickLook,
    actions,
    expanded: session.ui.quickLookExpanded,
    hoverKey: session.ui.quickLookHover,
  });
  if (route.page === "overview") return <HudiOverviewPage data={data} picture={picture} onNavigate={onNavigate} />;
  if (route.page !== "active-base-file") return <HudiRoutePage data={data} actions={actions} route={route} onNavigate={onNavigate} />;
  if (!route.within || !data.nested) {
    return (
      <HudiActiveBaseFilePage
        data={data}
        route={route}
        onNavigate={onNavigate}
        onOpenMember={BUILD_FORMAT_PARQUET ? () => void actions.openMemberAsTarget(route.fileRef) : undefined}
      >
        {route.within ? <MemberStructurePendingCard ui={session.ui} t={t} /> : undefined}
      </HudiActiveBaseFilePage>
    );
  }
  const page = route.within;
  const nested: ParquetInspectorData = { targetKind: "parquetFile", overview: null, quickLook: data.quickLook, ...data.nested, preview: data.preview, pageDetail: data.pageDetail, query: data.query };
  const subjectKey = addressedParquetSubjectKey({ root: "file", file: hudiRoute(route) });
  if (!subjectKey) return null;
  const member = (within: ParquetFileRoute): InspectionRoute => ({ root: "file", file: hudiRoute({ ...route, within }) });
  // The member file's own declared size, which is the denominator of every row
  // group inside it. The Instant's File Slice count is not.
  const memberClaims = hudiMemberClaims({
    item: data.currentPage?.items.find((item) => (
      item.kind === "activeBaseFile" && item.fileRef === route.fileRef
    )) ?? null,
    formats,
    t,
  });
  const content = <ParquetStructureView hostClaims={memberClaims} data={nested} route={page} actions={actions} ownerKey={session.tab.tabId} subjectKey={subjectKey} fileReference={route.fileRef} quickLookExpanded={session.ui.quickLookExpanded} quickLookHover={session.ui.quickLookHover} onOpenQuickLookIdentity={(identity) => { const level = parquetQuickLookRoute(identity); if (level) onNavigate(member(level)); }} reads={parquetArenaReads(session.ui, actions, page)} scrollTop={tableScroll} onScrollTopChange={rememberTableScroll} onOpenSchema={() => onNavigate(member({ page: "schema" }))} onOpenRowGroups={() => onNavigate(member({ page: "row-groups" }))} onOpenSchemaField={(fieldId) => onNavigate(member({ page: "schema-field", fieldId }))} onOpenStoredPayload={page.page === "page" ? () => onNavigate(member({ page: "page-stored-payload", rowGroup: page.rowGroup, column: page.column, parquetPage: page.parquetPage })) : undefined} />;
  const scope = page.page === "page-stored-payload" ? null : parquetFilePreviewScope(page);
  const wrapped = scope ? <StructureRoutePage scope={scope} ui={session.ui} actions={actions} introspect={page.page === "page" ? { busy: pageDetailIsLoading(data.pageDetail, subjectKey, page.rowGroup, page.column, page.parquetPage), onInvoke: () => void actions.loadParquetPageDetail(page.rowGroup, page.column, page.parquetPage) } : undefined}>{content}</StructureRoutePage> : content;
  return <HudiActiveBaseFilePage data={data} route={route} onNavigate={onNavigate} onOpenMember={BUILD_FORMAT_PARQUET ? () => void actions.openMemberAsTarget(route.fileRef) : undefined}>{wrapped}</HudiActiveBaseFilePage>;
}
function DeltaRouteView({ session, data, actions, route, tableScroll, rememberTableScroll, onNavigate }: { session: InspectionSessionBinding; data: DeltaInspectorData; actions: DeltaInspectorActions; route: DeltaTableRoute; tableScroll: number; rememberTableScroll(value: number): void; onNavigate(route: InspectionRoute): void }) {
    const { formats, t } = useI18n();
  // Above the Route branches, for the reason `IcebergRouteView` builds its
  // picture there: the branches below return early, and a member file draws the
  // Parquet picture `ParquetStructureView` composes rather than a second one.
  const asked = deltaQuickLookSubject(route);
  const picture = useQuickLookPicture({
    subject: asked && asked.fileReference === undefined ? asked.subject : null,
    quickLook: data.quickLook,
    actions,
    expanded: session.ui.quickLookExpanded,
    hoverKey: session.ui.quickLookHover,
  });
  if (route.page === "overview") return <DeltaOverviewPage data={data} picture={picture} onNavigate={onNavigate} />;
  if (route.page !== "active-file" && route.page !== "cdf-file") return <DeltaAccountRoutePage data={data} actions={actions} route={route} onNavigate={onNavigate} />;
  if (!route.within || !data.nested) {
    return (
      <DeltaActiveFilePage
        data={data}
        route={route}
        onOpenMember={BUILD_FORMAT_PARQUET ? () => void actions.openMemberAsTarget(route.fileReference) : undefined}
        onNavigate={onNavigate}
      >
        {route.within ? <MemberStructurePendingCard ui={session.ui} t={t} /> : undefined}
      </DeltaActiveFilePage>
    );
  }
  const page = route.within;
  const nested: ParquetInspectorData = { targetKind: "parquetFile", overview: null, quickLook: data.quickLook, ...data.nested, preview: data.preview, pageDetail: data.pageDetail, query: data.query };
  const deltaFileRoute = { root: "file" as const, file: deltaRoute(route) };
  const subjectKey = addressedParquetSubjectKey(deltaFileRoute);
  if (!subjectKey) return <DeltaActiveFilePage data={data} route={route} onNavigate={onNavigate} />;
  const memberRoute = (within: ParquetFileRoute): InspectionRoute => ({ root: "file", file: deltaRoute({ ...route, within }) });
  const memberClaims = deltaMemberClaims({
    item: data.currentPage?.items.find((item) => (
      item.kind === "activeFile" && item.value.fileReference === route.fileReference
    )) ?? null,
    formats,
    t,
  });
  const content = <ParquetStructureView hostClaims={memberClaims} data={nested} route={page} actions={actions} ownerKey={session.tab.tabId} subjectKey={subjectKey} fileReference={route.fileReference} quickLookExpanded={session.ui.quickLookExpanded} quickLookHover={session.ui.quickLookHover} onOpenQuickLookIdentity={(identity) => { const level = parquetQuickLookRoute(identity); if (level) onNavigate(memberRoute(level)); }} reads={parquetArenaReads(session.ui, actions, page)} scrollTop={tableScroll} onScrollTopChange={rememberTableScroll} onOpenSchema={() => onNavigate(memberRoute({ page: "schema" }))} onOpenRowGroups={() => onNavigate(memberRoute({ page: "row-groups" }))} onOpenSchemaField={(fieldId) => onNavigate(memberRoute({ page: "schema-field", fieldId }))} onOpenStoredPayload={page.page === "page" ? () => onNavigate(memberRoute({ page: "page-stored-payload", rowGroup: page.rowGroup, column: page.column, parquetPage: page.parquetPage })) : undefined} />;
  const scope = page.page === "page-stored-payload" ? null : parquetFilePreviewScope(page);
  return <DeltaActiveFilePage data={data} route={route} onOpenMember={BUILD_FORMAT_PARQUET ? () => void actions.openMemberAsTarget(route.fileReference) : undefined} onNavigate={onNavigate}>{scope ? <StructureRoutePage scope={scope} ui={session.ui} actions={actions} introspect={page.page === "page" ? { busy: pageDetailIsLoading(data.pageDetail, subjectKey, page.rowGroup, page.column, page.parquetPage), onInvoke: () => void actions.loadParquetPageDetail(page.rowGroup, page.column, page.parquetPage) } : undefined}>{content}</StructureRoutePage> : content}</DeltaActiveFilePage>;
}

function IcebergRouteView({
  session,
  data,
  actions,
  route,
  tableScroll,
  rememberTableScroll,
  onNavigate,
}: {
  session: InspectionSessionBinding;
  data: IcebergInspectorData;
  actions: IcebergInspectorActions;
  route: IcebergTableRoute;
  tableScroll: number;
  rememberTableScroll(value: number): void;
  onNavigate(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();
  // Above the Route branches, because several of them return early and a
  // picture composed after one would be a hook called conditionally. Only the
  // table's own subject is built here: a member file draws the Parquet picture
  // `ParquetStructureView` composes below, and a second host for it would put
  // two matrices on one page.
  const asked = icebergQuickLookSubject(route);
  const picture = useQuickLookPicture({
    subject: asked && asked.fileReference === undefined ? asked.subject : null,
    quickLook: data.quickLook,
    actions,
    expanded: session.ui.quickLookExpanded,
    hoverKey: session.ui.quickLookHover,
    // No drill and no identity label: the contract carries no Iceberg identity,
    // so no head and no cell of this picture opens an address (ADR-0087).
  });
  if (route.page === "overview") {
    return <IcebergOverviewPage data={data} picture={picture} onNavigate={onNavigate} />;
  }
  if (route.page !== "file-identity") {
    return (
      <IcebergAccountRoutePage
        data={data}
        actions={actions}
        route={route}
        onNavigate={onNavigate}
      />
    );
  }
  const memberRoute = (next: Partial<Extract<IcebergTableRoute, { page: "file-identity" }>>): InspectionRoute => ({
    root: "file",
    file: icebergRoute({ ...route, ...next, page: "file-identity" }),
  });
  // The member file's own declared totals, which are the denominators of every
  // physical listing below it. Absent when the identity is outside the retained
  // window, because a claims band is the wrong place to report an absence.
  const addressedIdentity = data.currentPage?.kind === "fileIdentities"
    ? data.currentPage.items.find((item): item is IcebergFileIdentityItem => (
        item.kind === "fileIdentity" && item.fileIdentityRef === route.identityRef
      )) ?? null
    : null;
  const memberClaims = icebergMemberClaims({ identity: addressedIdentity, formats, t });
  const inspectMember = route.fileFormat === "orc"
    ? () => onNavigate(memberRoute({
        within: null,
        physical: { kind: "orcFile", page: { page: "overview" } },
      }))
    : route.fileFormat === "avro"
      ? () => onNavigate(memberRoute({
          within: null,
          physical: { kind: "avroFile", page: { page: "overview" } },
        }))
      : route.fileFormat === "parquet"
        ? () => onNavigate(memberRoute({
            within: { page: "row-groups" },
            physical: null,
          }))
        : undefined;
  if (!route.within && !route.physical) {
    return (
      <IcebergFileIdentityPage
        data={data}
        route={route}
        onInspectMember={inspectMember}
        onOpenMember={route.fileRef && isBuiltInspectionFormat(route.fileFormat ?? "unknown")
          ? () => void actions.openMemberAsTarget(route.fileRef!)
          : undefined}
      />
    );
  }
  if (route.physical?.kind === "orcFile") {
    const page = route.physical.page;
    const nested = data.nestedOrc;
    if (!nested) {
      return (
        <IcebergFileIdentityPage data={data} route={route}>
          <MemberStructurePendingCard ui={session.ui} t={t} />
        </IcebergFileIdentityPage>
      );
    }
    const orcData: OrcInspectorData & { fileEvidence: OrcFileEvidence | null } = {
      targetKind: "orcFile",
      overview: null,
      quickLook: data.quickLook,
      ...nested,
      query: data.query,
    };
    if (page.page === "stream-stored-payload") {
      return <OrcStoredPayloadView data={orcData} stripe={page.stripe} stream={page.stream} />;
    }
    // No `read` on the member view below, on purpose. `sessionStructureRead`
    // answers for the Session's one busy token, which no Iceberg member loader
    // ever sets — handing it over would make this member claim to be loading
    // whenever some unrelated read held the token.
    return (
      <StructureRoutePage
        scope={{ kind: "file" }}
        ui={session.ui}
        actions={actions}
        introspect={page.page === "stream"
          ? {
              busy: orcData.streamDetail?.loading === true,
              onInvoke: () => void actions.introspectOrcStream(page.stripe, page.stream),
            }
          : undefined}
      >
        <OrcStructureView
          hostClaims={memberClaims}
          data={orcData}
          actions={actions}
          route={page}
          scrollTop={tableScroll}
          onScrollTopChange={rememberTableScroll}
          onOpenSchema={() => onNavigate(memberRoute({
            within: null,
            physical: { kind: "orcFile", page: { page: "schema" } },
          }))}
          onOpenStripes={() => onNavigate(memberRoute({
            within: null,
            physical: { kind: "orcFile", page: { page: "stripes" } },
          }))}
          onOpenStoredPayload={page.page === "stream"
            ? () => onNavigate(memberRoute({
                within: null,
                physical: {
                  kind: "orcFile",
                  page: {
                    page: "stream-stored-payload",
                    stripe: page.stripe,
                    stream: page.stream,
                  },
                },
              }))
            : undefined}
        />
      </StructureRoutePage>
    );
  }
  if (route.physical?.kind === "avroFile") {
    const page = route.physical.page;
    const nested = data.nestedAvro;
    if (!nested) {
      return (
        <IcebergFileIdentityPage data={data} route={route}>
          <MemberStructurePendingCard ui={session.ui} t={t} />
        </IcebergFileIdentityPage>
      );
    }
    const avroData: AvroInspectorData & { fileEvidence: AvroFileEvidence | null } = {
      targetKind: "avroFile",
      overview: null,
      quickLook: data.quickLook,
      ...nested,
      query: data.query,
    };
    if (page.page === "block-stored-payload") {
      return <AvroStoredPayloadView data={avroData} block={page.block} />;
    }
    return (
      <StructureRoutePage scope={{ kind: "file" }} ui={session.ui} actions={actions}>
        <AvroStructureView
          hostClaims={memberClaims}
          data={avroData}
          actions={actions}
          route={page}
          scrollTop={tableScroll}
          onScrollTopChange={rememberTableScroll}
          onOpenSchema={() => onNavigate(memberRoute({
            within: null,
            physical: { kind: "avroFile", page: { page: "schema" } },
          }))}
          onOpenBlocks={() => onNavigate(memberRoute({
            within: null,
            physical: { kind: "avroFile", page: { page: "blocks" } },
          }))}
          onOpenStoredPayload={page.page === "block"
            ? () => onNavigate(memberRoute({
                within: null,
                physical: {
                  kind: "avroFile",
                  page: { page: "block-stored-payload", block: page.block },
                },
              }))
            : undefined}
          onSchemaPageChange={actions.loadAvroSchemaPage}
          onBlockPageChange={actions.loadAvroBlockPage}
        />
      </StructureRoutePage>
    );
  }
  const page = route.within;
  if (!page || !data.nested) {
    return <IcebergFileIdentityPage data={data} route={route} />;
  }
  const nested: ParquetInspectorData = {
    targetKind: "parquetFile",
    overview: null,
    quickLook: data.quickLook,
    ...data.nested,
    preview: data.preview,
    pageDetail: data.pageDetail,
    query: data.query,
  };
  const subjectKey = addressedParquetSubjectKey({
    root: "file",
    file: icebergRoute(route),
  });
  if (!subjectKey) {
    return (
      <IcebergFileIdentityPage data={data} route={route}>
        <MemberStructurePendingCard ui={session.ui} t={t} />
      </IcebergFileIdentityPage>
    );
  }
  const previewScope = page.page === "page-stored-payload"
    ? null
    : parquetFilePreviewScope(page);
  const content = (
    <ParquetStructureView
      hostClaims={memberClaims}
      data={nested}
      route={page}
      actions={actions}
      ownerKey={session.tab.tabId}
      subjectKey={subjectKey}
      fileReference={route.fileRef ?? undefined}
      quickLookExpanded={session.ui.quickLookExpanded}
      quickLookHover={session.ui.quickLookHover}
      onOpenQuickLookIdentity={(identity) => {
        const level = parquetQuickLookRoute(identity);
        if (level) onNavigate(memberRoute({ within: level, physical: null }));
      }}
      reads={parquetArenaReads(session.ui, actions, page)}
      scrollTop={tableScroll}
      onScrollTopChange={rememberTableScroll}
      onOpenSchema={() => onNavigate(memberRoute({ within: { page: "schema" }, physical: null }))}
      onOpenRowGroups={() => onNavigate(memberRoute({ within: { page: "row-groups" }, physical: null }))}
      onOpenSchemaField={(fieldId) => onNavigate(memberRoute({
        within: { page: "schema-field", fieldId },
        physical: null,
      }))}
      onOpenStoredPayload={page.page === "page"
        ? () => onNavigate(routeToParquetLevel({
            root: "file",
            file: icebergRoute(route),
          }, {
            page: "page-stored-payload",
            rowGroup: page.rowGroup,
            column: page.column,
            parquetPage: page.parquetPage,
          }))
        : undefined}
    />
  );
  return previewScope ? (
    <StructureRoutePage
      scope={previewScope}
      ui={session.ui}
      actions={actions}
      introspect={page.page === "page"
        ? {
            busy: pageDetailIsLoading(
              data.pageDetail,
              subjectKey,
              page.rowGroup,
              page.column,
              page.parquetPage,
            ),
            onInvoke: () => void actions.loadParquetPageDetail(
              page.rowGroup,
              page.column,
              page.parquetPage,
            ),
          }
        : undefined}
    >
      {content}
    </StructureRoutePage>
  ) : content;
}

/**
 * The member file's structure, while the read that would fill it is in flight.
 *
 * A card rather than a bare div, because "still reading" is a coverage state
 * and a page that simply re-rendered its host without one told the reader the
 * member had nothing to show (ADR-0075). Rendered as a child of the format's
 * own file page, so the identity band above it still names the member.
 */
function MemberStructurePendingCard({
  ui,
  t,
}: {
  ui: InspectionSessionBinding["ui"];
  t: ReturnType<typeof useI18n>["t"];
}) {
  return (
    <AccountCard
      id="member-structure-pending"
      wide
      icon="dataFile"
      tone="data"
      title={t("route.memberStructureTitle")}
      bodyKind="none"
      question={t("route.readingFile")}
      coverage={readCoverage(sessionStructureRead(ui), { kind: "pending" })}
    />
  );
}

/**
 * The Paimon-native chain: overview, snapshot, schema, manifests, one manifest,
 * one data file, and — when the validated walk authorized that file — the
 * existing Parquet level views nested inside the same Tab.
 */
function PaimonRouteView({
  session,
  formatCapabilities,
  data,
  actions,
  tableScroll,
  rememberTableScroll,
  onNavigate,
}: {
  session: InspectionSessionBinding;
  formatCapabilities: FormatCapabilities;
  data: PaimonInspectorData;
  actions: PaimonInspectorActions;
  tableScroll: number;
  rememberTableScroll(value: number): void;
  onNavigate(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();
  const { route, ui } = session;
  // Above the Route branches, because several of them return early and a
  // picture composed inside one would be a hook called conditionally. The pages
  // that state no picture simply drop it (ADR-0087).
  const picture = usePaimonQuickLookPicture({ route, data, actions, ui, onNavigate });
  if (route.root !== "file") return null;
  const page = route.file.kind === "paimonTable" ? route.file.page : null;
  const overview = data.overview;
  if (!page || !overview) return null;
  // Every Paimon Session carries a projection — the type says so and the only
  // producer builds one unconditionally. This used to be read through a cast
  // that widened the field to optional so three routes could guard on it,
  // which bought three unreachable loading pages and hid the fact that the
  // absences worth stating are inside the projection, not around it.
  const sessionProjection = data.sessionProjection;
  const tableHeight = "fill";
  const retainedJson = (kind: "snapshotJson" | "schemaJson") => {
    const projection = data.sessionProjection;
    const summary = kind === "snapshotJson"
      ? projection.currentRevision?.targetRevision.snapshotValue
      : projection.currentRevision?.targetRevision.schemaValue;
    const slot = projection.retainedText[kind];
    const loadedBytes = slot.committed === null
      ? 0
      : new TextEncoder().encode(slot.committed).byteLength;
    return {
      text: slot.committed,
      preview: summary?.previewUtf8 ?? null,
      pending: projection.currentRevisionRootPending || slot.pending,
      error: projection.currentRevision
        ? slot.error
        : projection.currentRevisionRootError,
      totalBytes: summary?.totalBytes ?? 0,
      loadedBytes,
      onRetry: () => void (projection.currentRevision
        ? actions.loadCurrentRevisionText(kind)
        : actions.loadCurrentRevisionRoot()),
    };
  };

  const tablePreviewScope = inspectionPreviewScopeForRoute(route);
  const atTableLevel = (content: ReactNode) => tablePreviewScope ? (
    <StructureRoutePage
      scope={tablePreviewScope}
      ui={ui}
      actions={actions}
      previewAdmission={projectPaimonPreview(formatCapabilities, page)}
    >
      {content}
    </StructureRoutePage>
  ) : content;

  /**
   * Where each retained Current Revision reading leads.
   *
   * The account views hand back the item a reader activated and nothing else,
   * so the Route vocabulary stays here — along with the two facts only this
   * layer holds: which bounded page the references were read out of, and which
   * partition label the Route already carries.
   */
  const retainedAccountPage = sessionProjection?.currentRevisionPage ?? null;
  const accountRequest = retainedAccountPage
    ? paimonAccountRequestForPage(retainedAccountPage)
    : undefined;
  const routeAccountRequest = paimonAccountRequestForRoute(route);
  const routeAccountFailure = paimonAccountPageFailureForCollection(
    sessionProjection.currentRevisionPageError,
    routeAccountRequest,
  );
  const routeAccountPending = paimonAccountPageReadForCollection(
    sessionProjection.currentRevisionPagePending,
    routeAccountRequest,
  );
  const functionAvailable = (functionId: Parameters<
    FormatCapabilities["capability"]
  >[0]) => formatFunctionIsRequestable(formatCapabilities, functionId);
  const manifestsAvailable = functionAvailable("paimon.manifests");
  const membershipAvailable = functionAvailable("paimon.membership");
  const layoutAvailable = functionAvailable("paimon.layout");
  const changelogAvailable = functionAvailable("paimon.changelog");
  const indexesAvailable = functionAvailable("paimon.indexes");
  const drills: PaimonAccountDrills = {
    ...(manifestsAvailable ? {
      openManifestOccurrence: (item) => onNavigate(routeForPaimonManifestOccurrence(item)),
      openManifestArtifact: (item) => void actions.loadCurrentRevisionPage({
        kind: "manifestEntries",
        parent: {
          kind: "manifestArtifact",
          manifestArtifactReference: item.manifestArtifactReference,
        },
        offset: 0,
        limit: paimonAccountPageLimit(),
      }),
      openManifestEntry: (item) => {
        const revealPath = paimonDataFileRevealPathForRoute(
          route,
          { kind: "manifestEntry", item },
        );
        onNavigate(routeForPaimonManifestEntry(
          item,
          accountRequest,
          revealPath.kind === "manifestEntry" ? revealPath : undefined,
        ));
      },
    } : {}),
    ...(membershipAvailable ? {
      openDataFileIdentity: (item) => onNavigate(
        routeForPaimonDataFileIdentity(
          item,
          accountRequest,
          paimonDataFileRevealPathForRoute(route),
        ),
      ),
      revealDataFileIdentity: (reference, source) => void actions.revealDataFileIdentity(
        reference,
        paimonDataFileRevealPathForRoute(route, source),
      ),
    } : {}),
    ...(layoutAvailable ? {
      openPartition: (item) => onNavigate(routeForPaimonPartition(
        item,
        item.typedValues.status === "available"
          ? formatPaimonPartitionValues(item.typedValues.values)
            || t("paimon.unpartitioned")
          : item.rawBinaryRowHex,
      )),
      openBucketCoordinate: (item) => onNavigate(routeForPaimonBucketCoordinate(
        item,
        paimonPartitionLabelForRoute(route, item.partitionReference),
      )),
    } : {}),
    ...(changelogAvailable ? {
      openChangelogEntry: (item) => onNavigate(
        routeForPaimonChangelogEntry(item, accountRequest),
      ),
    } : {}),
    ...(indexesAvailable ? {
      openIndexEntry: (item) => onNavigate(routeForPaimonIndexEntry(item)),
      openDeletionVector: (item) => onNavigate(
        routeForPaimonDeletionVector(
          item,
          accountRequest,
          paimonIndexLabelForRoute(route, item.indexEntryReference),
        ),
      ),
    } : {}),
  };
  const sectionNavigation = (key: PaimonCurrentRevisionSectionKey) => {
    const destination = routeForPaimonCurrentRevisionSection(key);
    return destination?.root === "file"
      && formatFileRouteIsRequestable(formatCapabilities, destination.file)
      ? () => onNavigate(destination)
      : undefined;
  };
  const overviewDestinationRoute = (
    destination: PaimonOverviewRevisionDestination,
  ): InspectionRoute => {
    switch (destination) {
      case "currentRevision":
        return { root: "file", file: paimonRoute({ page: "current-revision" }) };
      case "snapshot": return { root: "file", file: paimonRoute({ page: "snapshot" }) };
      case "schema": return { root: "file", file: paimonRoute({ page: "schema" }) };
      case "manifests":
        return routeForPaimonCurrentRevisionSection("manifestLedger")!;
      case "dataFiles": return routeForPaimonCurrentRevisionSection("activeFiles")!;
      case "layout": return routeForPaimonCurrentRevisionSection("layout")!;
      case "changelog": return routeForPaimonCurrentRevisionSection("changelog")!;
      case "indexes": return routeForPaimonCurrentRevisionSection("indexes")!;
    }
  };
  const canOpenOverviewDestination = (
    destination: PaimonOverviewRevisionDestination,
  ) => {
    const target = overviewDestinationRoute(destination);
    return target.root !== "file"
      || formatFileRouteIsRequestable(formatCapabilities, target.file);
  };
  const openOverviewRevisionDestination = (
    destination: PaimonOverviewRevisionDestination,
  ) => onNavigate(overviewDestinationRoute(destination));

  if (page.page === "overview") {
    return atTableLevel(
      // Same merge as the Parquet overview. Schema and Query keep their Outline
      // and Breadcrumb routes: no metric here names either of them, and giving
      // one a destination it does not describe would be worse than no shortcut.
      <PaimonOverviewPanel
        overview={overview}
        currentRevision={sessionProjection?.currentRevision}
        picture={picture}
        rootPending={sessionProjection?.currentRevisionRootPending ?? false}
        rootError={sessionProjection?.currentRevisionRootError ?? null}
        onOpenRevisionDestination={openOverviewRevisionDestination}
        canOpenRevisionDestination={canOpenOverviewDestination}
      />,
    );
  }
  if (page.page === "snapshot") {
    return atTableLevel(
      <PaimonSnapshotPanel
        overview={overview}
        retainedJson={retainedJson("snapshotJson")}
      />,
    );
  }
  if (page.page === "schema") {
    return atTableLevel(
      <PaimonSchemaTable
        overview={overview}
        retainedJson={retainedJson("schemaJson")}
      />,
    );
  }
  if (page.page === "current-revision") {
    return atTableLevel(
      <PaimonCurrentRevisionView
        data={data}
        actions={actions}
        onOpenSnapshot={canOpenOverviewDestination("snapshot")
          ? () => onNavigate(overviewDestinationRoute("snapshot"))
          : undefined}
        onOpenSchema={canOpenOverviewDestination("schema")
          ? () => onNavigate(overviewDestinationRoute("schema"))
          : undefined}
        onOpenManifests={sectionNavigation("manifestLedger")}
        onOpenDataFiles={sectionNavigation("activeFiles")}
        onOpenLayout={sectionNavigation("layout")}
        onOpenChangelog={sectionNavigation("changelog")}
        onOpenIndexes={sectionNavigation("indexes")}
      />,
    );
  }
  if (page.page === "capabilities") {
    return atTableLevel(
      <PaimonCapabilitiesView data={data} actions={actions} />,
    );
  }
  if (page.page !== "data-file") {
    const accountPage = sessionProjection.currentRevisionPage;
    return atTableLevel(
      <PaimonAccountPageView
        data={data}
        actions={actions}
        drills={drills}
        // The Layout Routes are the ones that address a node with members to
        // cross. Every other account page here lists metadata about the
        // Revision, which is not a partition of its stored weight.
        picture={page.page === "layout" && page.partitionReference ? picture : undefined}
        // Whether the retained page answers this Route is a Route question, and
        // the page view already knows how to say "not yet" without leaving.
        routePageRequest={routeAccountRequest}
        routePageStale={Boolean(
          accountPage
          && routeAccountRequest
          && !paimonRouteMatchesAccountPage(route, accountPage),
        )}
        selectedManifestEntryReference={page.page === "manifest-entry"
          ? page.manifestEntryReference
          : null}
        selectedChangelogEntryReference={page.page === "changelog"
          ? page.manifestEntryReference ?? null
          : null}
        selectedDeletionVectorReference={page.page === "deletion-vector"
          ? page.declarationReference
          : null}
      />,
    );
  }

  const identityPage = sessionProjection.currentRevisionPage;
  const identity = identityPage?.kind === "dataFileIdentities"
    ? identityPage.items.find((item) => (
        item.dataFileIdentityReference === page.dataFileIdentityReference
      ))
    : undefined;
  if (!identity) {
    // Three different absences wore one loading page here. The identity lives
    // in the account page, so an identity the Session cannot resolve means
    // that page is in flight, failed, or landed without this file in it — and
    // the last of those is a settled reading about a window, not a wait.
    return (
      <PaimonAbsentSubjectPage
        className="paimon-data-file-page"
        icon="dataFile"
        tone="data"
        kind={t("paimon.dataFileKind")}
        // Both labels are optional on this Route, and a Route with neither
        // genuinely has no name to give — saying so beats inventing one.
        name={page.dataFileName
          ?? page.dataFileIdentityReference
          ?? t("inspector.notReported")}
        title={t("paimon.dataFileKind")}
        question={routeAccountPending
          ? t("paimon.accountPageLoading")
          : undefined}
        coverage={routeAccountPending
          ? { kind: "pending" }
          : routeAccountFailure
            ? {
                kind: "unavailable",
                reason: routeAccountFailure,
              }
            : { kind: "notRetained", reason: t("paimon.dataFileOutsidePage") }}
      />
    );
  }

  const resolvedChildFormat = resolvePaimonChildFormat(session, page);

  // The nested levels genuinely are Parquet levels; there is no Parquet
  // overview, because the subject is a file inside a table rather than a
  // standalone Target.
  const nested: ParquetInspectorData | null = data.nested
    ? {
        targetKind: "parquetFile",
        overview: null,
        quickLook: data.quickLook,
        ...data.nested,
        pageDetail: data.pageDetail,
        preview: data.preview,
        query: data.query,
      }
    : null;
  const nestedOrc: (OrcInspectorData & { fileEvidence: OrcFileEvidence | null }) | null = data.nestedOrc
    ? {
        targetKind: "orcFile",
        overview: null,
        quickLook: data.quickLook,
        ...data.nestedOrc,
        query: data.query,
      }
    : null;
  const nestedAvro: (AvroInspectorData & { fileEvidence: AvroFileEvidence | null }) | null = data.nestedAvro
    ? {
        targetKind: "avroFile",
        overview: null,
        quickLook: data.quickLook,
        ...data.nestedAvro,
        query: data.query,
      }
    : null;
  const within = addressedParquetPage(route);
  const physical = page.physical ?? null;
  const orcStreamPage = physical?.kind === "orcFile"
    && physical.page.page === "stream"
    ? physical.page
    : null;
  const orcStoredPayloadPage = physical?.kind === "orcFile"
    && physical.page.page === "stream-stored-payload"
    ? physical.page
    : null;
  const avroBlockPage = physical?.kind === "avroFile"
    && physical.page.page === "block"
    ? physical.page
    : null;
  const avroStoredPayloadPage = physical?.kind === "avroFile"
    && physical.page.page === "block-stored-payload"
    ? physical.page
    : null;
  const subjectKey = addressedParquetSubjectKey(route);
  // A data file the walk refused, or one whose format this slice cannot open,
  // has no readable rows, so it gets no preview control rather than one that
  // would always fail.
  // A data file the walk did not authorize has no readable rows; the Data file
  // panel already says why, so the page shows its structure without a control.
  const scope = page.fileReference !== null
    && within?.page !== "page-stored-payload"
    ? physical
      ? { kind: "file" as const }
      : parquetFilePreviewScope(within ?? { page: "overview" })
    : null;
  const content = dataFileRouteContent({
    formatCapabilities,
    identity,
    formats,
    dataFilePage: page,
    rawValueView: (
      <PaimonRawValueWindowView
        data={data}
        expectedReference={"rawRetainedValueReference" in identity.statistics
          ? identity.statistics.rawRetainedValueReference
          : null}
        evidenceLabel={t("paimon.statistics")}
      />
    ),
    nested,
    nestedOrc,
    nestedAvro,
    physical,
    within,
    ownerKey: session.tab.tabId,
    subjectKey,
    ui,
    actions,
    tableHeight,
    tableScroll,
    rememberTableScroll,
    t,
    route,
    onNavigate,
  });
  if (!scope) return content;

  return (
    <StructureRoutePage
      scope={scope}
      ui={ui}
      actions={actions}
      previewAdmission={projectPaimonPreview(
        formatCapabilities,
        page,
        resolvedChildFormat,
      )}
      introspect={within?.page === "page"
        ? {
            admission: projectPaimonParquetPageIntrospect(
              formatCapabilities,
              page,
            ),
            busy: Boolean(nested && subjectKey && pageDetailIsLoading(
              nested.pageDetail,
              subjectKey,
              within.rowGroup,
              within.column,
              within.parquetPage,
            )),
            onInvoke: () => void actions.loadParquetPageDetail(
              within.rowGroup,
              within.column,
              within.parquetPage,
            ),
          }
          : undefined}
    >
      {content}
    </StructureRoutePage>
  );
}

/** The structural content at a data file, before the preview shell wraps it. */
/**
 * What the decoder read out of a nested data file, shaped for the two places
 * it shows.
 *
 * One discriminant. This used to be two parallel conditionals repeating the
 * same nestedOrc-then-nestedAvro cascade — one building the accounts, one the
 * claims — and an edit to one arm silently desynchronized the other.
 *
 * `pageClaims` carries the drills (the file's own page offers "Browse N native
 * Stripes", the same affordance a standalone Target's overview has); `claims`
 * is the identical readings undrilled, because a listing that states its own
 * denominator must not offer a drill to itself.
 */
function decodedFileEvidence({
  nestedOrc,
  nestedAvro,
  formats,
  t,
  openPhysical,
  canOpenPhysical,
}: {
  nestedOrc: (OrcInspectorData & { fileEvidence: OrcFileEvidence | null }) | null;
  nestedAvro: (AvroInspectorData & { fileEvidence: AvroFileEvidence | null }) | null;
  formats: ReturnType<typeof useI18n>["formats"];
  t: ReturnType<typeof useI18n>["t"];
  openPhysical(physicalRoute: NonNullable<
    Extract<PaimonTableRoute, { page: "data-file" }>["physical"]
  >): void;
  canOpenPhysical(physicalRoute: NonNullable<
    Extract<PaimonTableRoute, { page: "data-file" }>["physical"]
  >): boolean;
}): {
  accounts: ReactNode;
  pageClaims: readonly AccountClaim[];
  claims: readonly AccountClaim[];
} | null {
  if (nestedOrc?.fileEvidence) {
    const evidence = nestedOrc.fileEvidence;
    return {
      accounts: <OrcFileAccounts evidence={evidence} />,
      pageClaims: orcFileEvidenceClaims({
        evidence,
        formats,
        t,
        onOpenSchema: canOpenPhysical({ kind: "orcFile", page: { page: "schema" } })
          ? () => openPhysical({ kind: "orcFile", page: { page: "schema" } })
          : undefined,
        onOpenStripes: canOpenPhysical({ kind: "orcFile", page: { page: "stripes" } })
          ? () => openPhysical({ kind: "orcFile", page: { page: "stripes" } })
          : undefined,
      }),
      claims: orcFileEvidenceClaims({ evidence, formats, t }),
    };
  }
  if (nestedAvro?.fileEvidence) {
    const evidence = nestedAvro.fileEvidence;
    return {
      accounts: <AvroFileAccounts evidence={evidence} />,
      pageClaims: avroFileEvidenceClaims({
        evidence,
        formats,
        t,
        onOpenSchema: canOpenPhysical({ kind: "avroFile", page: { page: "schema" } })
          ? () => openPhysical({ kind: "avroFile", page: { page: "schema" } })
          : undefined,
        onOpenBlocks: canOpenPhysical({ kind: "avroFile", page: { page: "blocks" } })
          ? () => openPhysical({ kind: "avroFile", page: { page: "blocks" } })
          : undefined,
      }),
      claims: avroFileEvidenceClaims({ evidence, formats, t }),
    };
  }
  return null;
}

function dataFileRouteContent({
  formatCapabilities,
  identity,
  formats,
  dataFilePage,
  rawValueView,
  nested,
  nestedOrc,
  nestedAvro,
  physical,
  within,
  ownerKey,
  subjectKey,
  ui,
  actions,
  tableHeight,
  tableScroll,
  rememberTableScroll,
  t,
  route,
  onNavigate,
}: {
  formatCapabilities: FormatCapabilities;
  identity: PaimonDataFileIdentityItem;
  /**
   * The data file level this content is for. It arrives narrowed rather than
   * re-derived from the Route, because re-deriving it produced a `null` the
   * caller had already ruled out — and two loading pages guarding against it.
   */
  formats: ReturnType<typeof useI18n>["formats"];
  dataFilePage: Extract<PaimonTableRoute, { page: "data-file" }>;
  rawValueView: ReactNode;
  nested: ParquetInspectorData | null;
  nestedOrc: (OrcInspectorData & { fileEvidence: OrcFileEvidence | null }) | null;
  nestedAvro: (AvroInspectorData & { fileEvidence: AvroFileEvidence | null }) | null;
  physical: Extract<PaimonTableRoute, { page: "data-file" }>["physical"];
  within: ParquetFileRoute | null;
  ownerKey: string;
  subjectKey: string | null;
  ui: InspectionSessionBinding["ui"];
  actions: PaimonInspectorActions;
  tableHeight: ViewportHeight;
  tableScroll: number;
  rememberTableScroll(value: number): void;
  t: ReturnType<typeof useI18n>["t"];
  route: InspectionRoute;
  onNavigate(route: InspectionRoute): void;
}): ReactNode {
  const parquetPageIntrospect = projectPaimonParquetPageIntrospect(
    formatCapabilities,
    dataFilePage,
  );
  const orcStreamIntrospect = projectPaimonOrcStreamIntrospect(
    formatCapabilities,
    dataFilePage,
  );
  const avroBlockDetail = projectPaimonAvroBlockDetail(
    formatCapabilities,
    dataFilePage,
  );
  const parquetPageIntrospectAvailable = formatActionIsPresented(parquetPageIntrospect);
  const orcStreamIntrospectAvailable = formatActionIsPresented(orcStreamIntrospect);
  const avroBlockDetailAvailable = formatActionIsPresented(avroBlockDetail);
  const standaloneReference = identity.structureAvailability.status === "available"
    ? dataFilePage.fileReference ?? identity.fileReference
    : null;
  // The two provenances about this one file, derived beside each other so a
  // page cannot show one without the other being in scope. `declared` is what
  // the Revision's Manifest records; `decoded` is what the file's own decoder
  // read, present once the staged child's evidence has arrived.
  const declaredClaims = paimonDataFileClaims({ identity, formats, t });
  const openPhysical = (physicalRoute: NonNullable<
    Extract<PaimonTableRoute, { page: "data-file" }>["physical"]
  >) => onNavigate({
    root: "file",
    file: paimonRoute({ ...dataFilePage, within: null, physical: physicalRoute }),
  });
  const canOpenPhysical = (physicalRoute: NonNullable<
    Extract<PaimonTableRoute, { page: "data-file" }>["physical"]
  >) => formatFileRouteIsRequestable(
    formatCapabilities,
    paimonRoute({ ...dataFilePage, within: null, physical: physicalRoute }),
  );
  const childStructureAvailable = identity.fileFormat === "orc"
    ? formatFunctionIsRequestable(formatCapabilities, "paimon.child.orc.structure")
    : identity.fileFormat === "avro"
      ? formatFunctionIsRequestable(formatCapabilities, "paimon.child.avro.structure")
      : true;
  const decoded = childStructureAvailable
    ? decodedFileEvidence({
        nestedOrc,
        nestedAvro,
        formats,
        t,
        openPhysical,
        canOpenPhysical,
      })
    : null;
  // The way out of a nested file, on the level whose subject it acts on. The
  // Manifest's identity record is a different subject: it says what the
  // Revision claims about this file, not what the file is.
  const standaloneTargetAvailable = isBuiltInspectionFormat(identity.fileFormat)
    && (identity.fileFormat !== "parquet" || formatFileRouteIsRequestable(
      formatCapabilities,
      parquetRoute({ page: "overview" }),
    ));
  const openStandalone = standaloneReference !== null
    && identity.membership === "active"
    && standaloneTargetAvailable
    ? () => void actions.openDataFileReferenceAsTarget(standaloneReference)
    : undefined;
  if (physical?.kind === "orcFile" && physical.page.page !== "overview") {
    if (physical.page.page === "stream-stored-payload") {
      const storedPage = physical.page;
      return (
        <>
          <OrcStoredPayloadView
            data={nestedOrc ?? {
              targetKind: "orcFile",
              overview: null,
              quickLook: {},
              schema: null,
              stripes: null,
              columns: {},
              streams: {},
              streamDetails: {},
              streamDetail: null,
              preview: null,
              pageDetail: null,
              query: null,
            }}
            stripe={storedPage.stripe}
            stream={storedPage.stream}
          />
        </>
      );
    }
    const streamPage = physical.page.page === "stream" ? physical.page : null;
    return (
      <>
        {/* No `read` here on purpose. `sessionStructureRead` answers for the
          * Session's one busy token, and on a Paimon Route that token can be
          * `manifests` — an Outline fetch with nothing to do with this file's
          * arena. Handing it to the format view would make an out-of-window
          * Stripe claim to be loading whenever the reader expands a manifest
          * node. A walk that genuinely failed is reported one level up, where
          * the arena itself is absent. */}
        {nestedOrc
          ? (
              <OrcStructureView
                hostClaims={decoded?.claims ?? declaredClaims}
                data={nestedOrc}
                actions={actions}
                route={physical.page}
                scrollTop={tableScroll}
                onScrollTopChange={rememberTableScroll}
                streamIntrospectAvailable={orcStreamIntrospectAvailable}
                onOpenStoredPayload={streamPage && orcStreamIntrospectAvailable
                  ? () => onNavigate({
                      root: "file",
                      file: paimonRoute({
                        ...dataFilePage,
                        within: null,
                        physical: {
                          kind: "orcFile",
                          page: {
                            page: "stream-stored-payload",
                            stripe: streamPage.stripe,
                            stream: streamPage.stream,
                          },
                        },
                      }),
                    })
                  : undefined}
              />
            )
          : nestedStructurePending(identity, ui, t)}
      </>
    );
  }
  if (physical?.kind === "avroFile" && physical.page.page !== "overview") {
    if (physical.page.page === "block-stored-payload") {
      const storedPage = physical.page;
      return (
        <>
          <AvroStoredPayloadView
            data={nestedAvro ?? {
              targetKind: "avroFile",
              overview: null,
              quickLook: {},
              header: null,
              schema: null,
              blocks: null,
              blockDetails: {},
              blockDetail: null,
              preview: null,
              pageDetail: null,
              query: null,
            }}
            block={storedPage.block}
          />
        </>
      );
    }
    const blockPage = physical.page.page === "block" ? physical.page : null;
    const navigateAvroPhysical = (page: AvroFileRoute) => {
      onNavigate({
        root: "file",
        file: paimonRoute({
          ...dataFilePage,
          within: null,
          physical: { kind: "avroFile", page },
        }),
      });
    };
    return (
      <>
        {/* No `read` here on purpose. `sessionStructureRead` answers for the
          * Session's one busy token, and on a Paimon Route that token can be
          * `manifests` — an Outline fetch with nothing to do with this file's
          * arena. Handing it to the format view would make an out-of-window
          * Block claim to be loading whenever the reader expands a manifest
          * node. A walk that genuinely failed is reported one level up, where
          * the arena itself is absent. */}
        {nestedAvro
          ? (
              <AvroStructureView
                hostClaims={decoded?.claims ?? declaredClaims}
                data={nestedAvro}
                actions={actions}
                route={physical.page}
                scrollTop={tableScroll}
                onScrollTopChange={rememberTableScroll}
                onOpenSchema={() => navigateAvroPhysical({ page: "schema" })}
                onOpenBlocks={() => navigateAvroPhysical({ page: "blocks" })}
                blockDetailAvailable={avroBlockDetailAvailable}
                onOpenStoredPayload={blockPage && avroBlockDetailAvailable
                  ? () => navigateAvroPhysical({
                      page: "block-stored-payload",
                      block: blockPage.block,
                    })
                  : undefined}
                onSchemaPageChange={actions.loadAvroSchemaPage}
                onBlockPageChange={actions.loadAvroBlockPage}
              />
            )
          : nestedStructurePending(identity, ui, t)}
      </>
    );
  }
  if (!within || !nested) {
    // `nested` is null on this path by construction, so there is no retained
    // Row Group window to show — only the file's own identity and statistics.
    // The retained raw value goes inside the panel's own page rather than
    // beside it: a card composed outside the shell has no identity band and
    // falls into whatever grid the caller happens to provide.
    const parquetRoot = identity.fileFormat === "parquet";
    return (
      <PaimonDataFileIdentityPanel
        identity={identity}
        // Raw retained values belong to the membership account. A child Route
        // may temporarily fall back to this identity while its own arena is
        // loading, but it must not expose a membership action that runtime
        // admission will reject for that Route.
        actions={within === null && physical === null
          && (standaloneReference || parquetRoot)
          ? actions
          : undefined}
        decodedAccounts={decoded?.accounts}
        decodedClaims={decoded?.pageClaims}
        onOpenStandalone={openStandalone}
      >
        {parquetRoot ? rawValueView : null}
      </PaimonDataFileIdentityPanel>
    );
  }

  // The nested Parquet levels are the same Parquet, so they are the same
  // pages. Composing them a second time here is what let the standalone and
  // in-Paimon readings of one row group drift apart, and it is also what made
  // every level restate the parent identity the Breadcrumb already carries.
  return (
    <ParquetStructureView
      hostClaims={declaredClaims}
      data={nested}
      route={within}
      actions={actions}
      ownerKey={ownerKey}
      subjectKey={subjectKey ?? identity.dataFileIdentityReference}
      fileReference={dataFilePage.fileReference ?? undefined}
      quickLookExpanded={ui.quickLookExpanded}
      quickLookHover={ui.quickLookHover}
      quickLookAvailable={formatActionIsPresented(projectPaimonQuickLook(
        formatCapabilities,
        dataFilePage,
      ))}
      canOpenRoute={(destination) => {
        const target = routeToParquetLevel(route, destination);
        return target.root === "file"
          && formatFileRouteIsRequestable(formatCapabilities, target.file);
      }}
      onOpenQuickLookIdentity={(quickLookIdentity) => {
        const level = parquetQuickLookRoute(quickLookIdentity);
        if (level) onNavigate(routeToParquetLevel(route, level));
      }}
      reads={parquetArenaReads(ui, actions, within)}
      scrollTop={tableScroll}
      onScrollTopChange={rememberTableScroll}
      onOpenSchemaField={(fieldId) => onNavigate(routeToParquetLevel(route, {
        page: "schema-field",
        fieldId,
      }))}
      onOpenStoredPayload={within.page === "page" && parquetPageIntrospectAvailable
        ? () => onNavigate(routeToParquetLevel(route, {
            page: "page-stored-payload",
            rowGroup: within.rowGroup,
            column: within.column,
            parquetPage: within.parquetPage,
          }))
        : undefined}
    />
  );
}

function rowGroupOf(page: ParquetFileRoute): number {
  return page.page === "row-group"
    || page.page === "column-chunk"
    || page.page === "page"
    || page.page === "page-stored-payload"
    ? page.rowGroup
    : -1;
}

/**
 * Whether the one Page Detail request in flight is for this exact Page. The
 * state is Session-wide and a Page's coordinates repeat across data files, so
 * the subject key is what keeps two Tabs from sharing a spinner.
 */
function pageDetailIsLoading(
  state: InspectionPageDetailState | null,
  subjectKey: string,
  rowGroup: number,
  column: number,
  page: number,
) {
  return Boolean(
    state?.loading
    && state.subjectKey === subjectKey
    && state.rowGroup === rowGroup
    && state.column === column
    && state.page === page,
  );
}

/**
 * What each bounded Parquet arena is actually doing, for the views that must
 * distinguish a read in flight from a read that failed from a settled absence.
 *
 * The Session carries one busy token and one error at a time, so at most one
 * arena is ever non-settled. Everything else is settled by construction, which
 * is the honest default: an arena that is not being read and did not fail holds
 * whatever it holds.
 */
function parquetArenaReads(
  ui: InspectionSessionBinding["ui"],
  actions: InspectionSessionBinding["actions"],
  route: ParquetFileRoute | null,
): ParquetArenaReads {
  const settled = { kind: "settled" } as const;
  const reads: ParquetArenaReads = {
    rowGroups: settled,
    columnChunks: settled,
    pages: settled,
  };
  const arena = ui.busy === "row-groups"
    ? "rowGroups" as const
    : ui.busy === "columns"
      ? "columnChunks" as const
      : ui.busy === "pages"
        ? "pages" as const
        : null;
  if (arena) return { ...reads, [arena]: { kind: "reading" } };
  if (ui.error && ui.errorCategory === "metadata") {
    // The error names no arena, so it belongs to the one this Route is asking
    // for. Retrying is re-asking for exactly that window.
    const failed = {
      kind: "failed" as const,
      error: ui.error,
      retry: () => void retryParquetArena(actions, route),
    };
    if (route?.page === "row-groups" || route?.page === "overview") {
      return { ...reads, rowGroups: failed };
    }
    if (route?.page === "row-group") return { ...reads, columnChunks: failed };
    if (route?.page === "column-chunk") return { ...reads, pages: failed };
  }
  return reads;
}

function retryParquetArena(
  actions: InspectionSessionBinding["actions"],
  route: ParquetFileRoute | null,
): void {
  if (
    actions.targetKind !== "parquetFile"
    && actions.targetKind !== "paimonTable"
    && actions.targetKind !== "icebergTable"
    && actions.targetKind !== "deltaTable"
    && actions.targetKind !== "hudiTable"
  ) return;
  if (!route) return;
  if (route.page === "row-groups" || route.page === "overview") {
    void actions.loadRowGroupPage(0);
    return;
  }
  if (route.page === "row-group") {
    void actions.loadColumnChunkPage(route.rowGroup, 0);
    return;
  }
  if (route.page === "column-chunk") {
    void actions.loadParquetPagePage(route.rowGroup, route.column, 0);
  }
}

/**
 * What the Session's structure read is doing, for the views whose absences
 * would otherwise all read the same.
 *
 * The Session carries one busy token and one error at a time, so this is one
 * answer per route rather than per arena — which is all ORC and Avro need,
 * since each of their routes reads one window.
 */
function sessionStructureRead(ui: InspectionSessionBinding["ui"]): AccountRead {
  if (structureReadInFlight(ui.busy)) return { kind: "reading" };
  if (ui.error && ui.errorCategory === "metadata") {
    return { kind: "failed", error: ui.error };
  }
  return { kind: "settled" };
}

/** The column paths a target's query surface exposes, for SQL completion. */
function queryCompletionFields(data: InspectionSessionBinding["data"]): string[] {
  if (data.targetKind === "parquetFile") {
    return sqlCompletionFields(data.overview?.schema ?? []);
  }
  if (data.targetKind === "paimonTable") {
    return data.overview?.fields.map((field) => field.name) ?? [];
  }
  if (data.targetKind === "icebergTable") {
    return data.currentPage?.kind === "schemaFields"
      ? data.currentPage.items
        .filter((item) => item.kind === "schemaField")
        .map((field) => field.name)
      : [];
  }
  if (data.targetKind === "avroFile") return [];
  if (data.targetKind === "csvFile") return data.overview?.fields ?? [];
  return data.targetKind === "orcFile" ? data.schema?.items
    .map((field) => field.fieldName)
    .filter((name): name is string => Boolean(name)) ?? [] : [];
}

/**
 * The route's page-scoped actions, offered to the shell's identity bar.
 *
 * Wrapped only where this page's own data can be read: a control that cannot do
 * what it says is worse than no control, so a route with no readable rows
 * renders its content bare rather than offering a dead button or redirecting
 * somewhere else.
 *
 * Preview is frame, not evidence: it reads rows into a Tool View for the whole
 * subject this bar names, and no single card holds that reading, so it belongs
 * here. An Introspect is not the same case. It admits several cards at once,
 * but ADR-0080 sites it on the one account that holds what the read returns —
 * hosting a control declares no coverage, so no card is made to speak for a
 * reading it does not hold. ORC's Stream Introspect now sits on that page's
 * Stored payload card, and this bar carries Preview alone where this route once
 * drew a whole strip above the shell for the same kind of control.
 *
 * That strip is gone. It spent a band of every File route on one right-aligned
 * button, stacked directly over the identity bar's right-aligned readiness tag
 * and revision, so the page opened on three trailing items of three widths
 * before it said anything. The prose went earlier for a related reason: an
 * eyebrow and a paragraph put a second header above the band, and the two
 * disagreed about what the page was. The band names the subject, and the
 * buttons name themselves.
 */
function StructureRoutePage({
  scope,
  ui,
  actions,
  previewAdmission,
  introspect,
  children,
}: {
  scope: InspectionPreviewScope;
  ui: InspectionSessionBinding["ui"];
  actions: InspectionSessionBinding["actions"];
  /** Omitted for legacy formats that have not crossed the #248 seam yet. */
  previewAdmission?: FormatNativeActionProjection<"preview">;
  introspect?: {
    /** Omitted for legacy table adapters outside the #248 managed pair. */
    admission?: FormatNativeActionProjection<"pageIntrospect">;
    busy: boolean;
    onInvoke(): void;
  };
  children: ReactNode;
}) {
  const loading = ui.busy === "preview";
  const previewVisible = formatActionIsPresented(previewAdmission);
  const introspectVisible = introspect !== undefined
    && formatActionIsPresented(introspect.admission);
  const routeActions = previewVisible || introspectVisible
    ? (
        <>
          {previewVisible && (
            <DataActionButton
              kind="preview"
              busy={loading}
              disabled={ui.busy !== null && !loading}
              onInvoke={() => void actions.loadPreview(scope, 0)}
            />
          )}
          {introspectVisible && introspect && (
            <DataActionButton
              kind="introspect"
              busy={introspect.busy}
              disabled={ui.busy === "opening" || ui.busy === "query"}
              onInvoke={introspect.onInvoke}
            />
          )}
        </>
      )
    : null;
  return (
    <RouteActionScope actions={routeActions}>
      <div className="data-route-page">{children}</div>
    </RouteActionScope>
  );
}

/**
 * An unresolved Paimon child keeps the existing source-controlled path until
 * retained identity can name its function. Applicability and startup selection
 * are terminal presentation decisions and therefore remove the control.
 */
function formatActionIsPresented(
  action: FormatNativeActionProjection | undefined,
): boolean {
  if (action === undefined) return true;
  if (action.kind === "function") return isRequestableCallability(action.callability);
  return action.kind === "unresolved";
}

/**
 * A Paimon data file whose format-native arena has not answered yet.
 *
 * The arena is projected from the Session's own format metadata and appears
 * the moment the first reading for this file lands, so on this route its
 * absence has only two causes: the walk failed, or it has not answered. There
 * is no third — a settled walk that found nothing would still have flipped the
 * subject key — which is why a bare absence reads `pending` here and would be
 * a lie almost anywhere else.
 */
function nestedStructurePending(
  identity: PaimonDataFileIdentityItem,
  ui: InspectionSessionBinding["ui"],
  t: ReturnType<typeof useI18n>["t"],
) {
  return (
    <PaimonAbsentSubjectPage
      className="paimon-nested-structure-page"
      icon="dataFile"
      tone="data"
      kind={t("paimon.dataFileKind")}
      name={identity.fileName}
      address={t("paimon.dataFileAddress", {
        format: identity.fileFormat.toUpperCase(),
      })}
      title={t("paimon.nestedStructureTitle")}
      question={t("route.readingFile")}
      coverage={readCoverage(sessionStructureRead(ui), { kind: "pending" })}
    />
  );
}
