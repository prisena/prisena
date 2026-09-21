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
  BUILD_FORMAT_ICEBERG, BUILD_FORMAT_PARQUET,
  BUILD_QUERY, isBuiltInspectionFormat,
} from "../../buildSelection";
import { AccountCard } from "../primitives/AccountCard";
import type {
  IcebergFileIdentityItem,
  AvroFileRoute,
  InspectionRoute,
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
  OrcInspectorData,
  ParquetFileOverview,
  ParquetFileRoute,
  ParquetInspectorData,
  ParquetPage,
  QueryResult,
  RunRoutePage,
} from "../../types";
import {
  addressedParquetSubjectKey,
  avroRoute,
  icebergRoute,
  deltaRoute,
  hudiRoute,
  inspectionRouteKey,
  overviewFileRoute,
  routeToParquetLevel,
} from "../../workbench/inspectionRoute";
import {
  parquetFilePreviewScope,
} from "../../workbench/previewScope";
import {
  ParquetStructureView,
} from "../parquet/ParquetAccountPages";
import {
  pageDetailIsLoading,
  parquetArenaReads,
} from "../parquet/ParquetFileRouteView";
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
import { RevisionLinkScope } from "../primitives/AccountGridPage";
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
  OrcStoredPayloadView,
  OrcStructureView,
} from "../orc/OrcStructureViews";
import {
  AvroStoredPayloadView,
  AvroStructureView,
} from "../avro/AvroStructureViews";
import { CsvStructureView } from "../csv/CsvStructureViews";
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
  formatActionIsRequestable,
  isRequestableCallability,
  bundledFormatFrontendModule,
  useFormatCapabilities,
  type FormatCapabilities,
  type ProjectedFormatFunction,
} from "../../formats/frontend";
import {
  FormatRouteFrame as StructureRoutePage,
  formatActionIsPresented,
} from "./FormatRouteFrame";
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

  const frontendModule = bundledFormatFrontendModule(route.file.kind);
  const modulePresentation = frontendModule.renderFile?.({
    session,
    route: route.file,
    capabilities: formatCapabilities,
    tableScroll,
    rememberTableScroll,
    onNavigate,
  });
  if (modulePresentation !== undefined) return modulePresentation;

  if (data.targetKind === "paimonTable") {
    throw new Error("Selected Paimon frontend has no File renderer");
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
  return null;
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


/** Avro's own chain: overview, header, schema, blocks, one block. */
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
