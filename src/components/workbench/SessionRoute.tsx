import {
  memo,
  useCallback,
  useLayoutEffect,
  useRef,
  type ReactNode,
} from "react";
import { useI18n } from "../../i18n";
import type {
  InspectionRoute,
  InspectionPageDetailState,
  InspectionSessionBinding,
  PaimonInspectorActions,
  PaimonInspectorData,
  PaimonManifestEntry,
  PaimonTableRoute,
  ParquetFileOverview,
  ParquetFileRoute,
  ParquetInspectorData,
  ParquetPage,
  ParquetPreviewScope,
  QueryResult,
  SchemaField,
} from "../../types";
import {
  addressedParquetPage,
  addressedParquetSubjectKey,
  inspectionRouteKey,
  paimonRoute,
  parquetRoute,
  parquetRoutePage,
  routeToParquetLevel,
} from "../../workbench/inspectionRoute";
import {
  parquetPageCollectionKey,
  parquetPreviewScopeForFileRoute,
} from "../../workbench/previewScope";
import { findSchemaTrace } from "../../workbench/schemaTrace";
import {
  ArrowPanel,
  ColumnChunkTable,
  OverviewPanel,
  QueryEditor,
  RowGroupTable,
  SchemaTree,
} from "../InspectorViews";
import { Panel } from "../Panel";
import { DefinitionRows } from "../primitives/DefinitionRows";
import { DataActionButton } from "../primitives/DataActionButton";
import { Tag } from "../primitives/Tag";
import { SqlHighlightedCode, sqlCompletionFields } from "../SqlEditor";
import { StorageTypeTag } from "../StorageSemantics";
import {
  ColumnChunkDetails,
  matchingParquetPageDetailState,
  parquetPageDetailIdentity,
  pageStoredBytesTriggerId,
  ParquetPageDetailEvidence,
  ParquetPageDetails,
  RowGroupDetails,
  storedByteSample,
} from "../parquet/ParquetDetailInspector";
import { ByteSampleView } from "../parquet/ByteSampleView";
import { ParquetPageTable } from "../parquet/ParquetPageViews";
import {
  ContainmentNotice,
  PaimonDataFilePanel,
  PaimonManifestEntryTable,
  PaimonManifestTable,
  PaimonOverviewPanel,
  PaimonSchemaTable,
  PaimonSnapshotPanel,
} from "../paimon/PaimonStructureViews";
import type { ViewportHeight } from "../VirtualTable";
import { PlanPane } from "../plan/PlanPane";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";
import { WorkbenchLoadingState } from "./WorkbenchLoadingState";
import {
  useWorkbenchActions,
  useWorkbenchPane,
  type WorkbenchScrollMemory,
} from "../WorkbenchProjectionContext";

export const SessionRoute = memo(function SessionRoute({
  session,
}: {
  session: InspectionSessionBinding;
}) {
  const { runningSessionId, scrollMemory } = useWorkbenchPane();
  const workspaceActions = useWorkbenchActions();
  const onNavigate = useCallback((route: InspectionRoute) => {
    workspaceActions.navigate(session.tab.tabId, route);
  }, [session.tab.tabId, workspaceActions]);
  const key = `${session.tab.tabId}:${inspectionRouteKey(session.route)}:page`;
  const heightMode = routeHeightMode(session.route);

  return (
    <ScrollablePage memory={scrollMemory} memoryKey={key} heightMode={heightMode}>
      <SessionRouteView
        session={session}
        scrollMemory={scrollMemory}
        queryBlocked={Boolean(
          runningSessionId
          && runningSessionId !== session.tab.sessionId
        )}
        onNavigate={onNavigate}
      />
    </ScrollablePage>
  );
});

function ScrollablePage({
  memory,
  memoryKey,
  heightMode,
  children,
}: {
  memory: WorkbenchScrollMemory;
  memoryKey: string;
  heightMode: RouteHeightMode;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (ref.current) ref.current.scrollTop = memory.read(memoryKey);
  }, [memory, memoryKey]);
  return (
    <div
      ref={ref}
      className={`session-page-scroll is-${heightMode}`}
      onScroll={(event) => memory.write(memoryKey, event.currentTarget.scrollTop)}
    >
      <div className={`session-page-content is-${heightMode}`}>{children}</div>
    </div>
  );
}

type RouteHeightMode = "flow" | "fill" | "stack-fill";

function routeHeightMode(
  route: InspectionRoute,
): RouteHeightMode {
  if (route.root === "query") return "fill";
  if (route.root === "run") return route.page === "summary" ? "flow" : "fill";
  if (route.file.kind === "paimonTable") {
    return paimonRouteHeightMode(route.file.page);
  }
  return parquetLevelHeightMode(parquetRoutePage(route.file));
}

/**
 * A route that fills gives its collection a definite height to measure against.
 * A route that flows does not, so a collection inside it must size to its own
 * content — getting this wrong renders the collection at zero height rather
 * than failing visibly.
 */
function paimonRouteHeightMode(page: PaimonTableRoute): RouteHeightMode {
  switch (page.page) {
    case "overview":
    case "snapshot":
    // The Schema panel wraps its cards rather than filling the page, so the
    // route must not hand it a height to stretch into.
    case "schema":
      return "flow";
    case "manifests":
    case "manifest":
      return "fill";
    case "data-file":
      return page.within
        ? parquetLevelHeightMode(page.within)
        : "stack-fill";
  }
}

function parquetLevelHeightMode(
  page: ParquetFileRoute | null,
): RouteHeightMode {
  if (!page) return "flow";
  if (page.page === "schema" || page.page === "row-groups") return "fill";
  if (page.page === "row-group" || page.page === "column-chunk") {
    return "stack-fill";
  }
  return "flow";
}

function SessionRouteView({
  session,
  scrollMemory,
  queryBlocked = false,
  onNavigate,
}: {
  session: InspectionSessionBinding;
  scrollMemory: WorkbenchScrollMemory;
  queryBlocked?: boolean;
  onNavigate(route: InspectionRoute): void;
}) {
  const { t } = useI18n();
  const { route, data, ui, actions, tab: sessionReference } = session;
  const tableKey = `${sessionReference.sessionId}:${inspectionRouteKey(route)}:table`;
  const tableScroll = scrollMemory.read(tableKey);
  const rememberTableScroll = (value: number) => scrollMemory.write(tableKey, value);
  const structureLoadingMessage = route.root !== "file"
    ? null
    : ui.busy === "row-groups"
      ? t("route.readingRowGroups")
      : ui.busy === "columns"
        ? t("route.readingColumnChunks")
        : ui.busy === "pages"
          ? t("route.readingPages")
          : ui.busy === "manifests"
            ? t("route.readingManifests")
            : ui.busy === "opening"
              ? t("workspace.openingMessage")
              : null;
  if (structureLoadingMessage !== null) {
    return (
      <WorkbenchLoadingState
        className="is-structure"
        title={t("route.loadingTitle")}
        message={structureLoadingMessage}
      />
    );
  }
  if (route.root === "query") {
    return (
      <QueryEditor
        sessionId={sessionReference.sessionId}
        query={null}
        sql={ui.queryDraft}
        running={ui.busy === "query"}
        disabled={queryBlocked || (ui.busy !== null && ui.busy !== "query")}
        sourceName={sessionReference.sourceName}
        completionFields={queryCompletionFields(data)}
        error={ui.error}
        errorCategory={ui.errorCategory}
        unavailableReason={data.targetKind === "paimonTable"
          && data.overview?.query.status === "disabled"
          ? data.overview.query.reason
          : null}
        onSqlChange={actions.updateQueryDraft}
        onRun={actions.runQuery}
      />
    );
  }
  if (route.root === "run") {
    if (route.page === "summary") {
      return <RunSummary query={data.query} onNavigate={onNavigate} />;
    }
    if (route.page === "plans") {
      return <PlanPane query={data.query} height="fill" tabId={session.tab.tabId} />;
    }
    if (route.page === "results") {
      return (
        <div className="run-result-tool-bridge" role="status">
          <WorkbenchIcon name="results" />
          <strong>{t("results.title")}</strong>
          <p>{t("results.openInTool")}</p>
        </div>
      );
    }
    return <ArrowPanel query={data.query} height="fill" />;
  }

  if (data.targetKind === "paimonTable" && actions.targetKind === "paimonTable") {
    return (
      <PaimonRouteView
        session={session}
        data={data}
        actions={actions}
        tableScroll={tableScroll}
        rememberTableScroll={rememberTableScroll}
        onNavigate={onNavigate}
      />
    );
  }
  if (data.targetKind !== "parquetFile") return null;
  const page = parquetRoutePage(route.file);
  if (!page) return null;
  const overview = data.overview;
  if (!overview) return null;
  const subjectKey = addressedParquetSubjectKey(route);
  if (!subjectKey) return null;
  const tableHeight = "fill";
  const previewScope = page.page === "page-stored-payload"
    ? null
    : parquetPreviewScopeForFileRoute(page);
  let routeContent: ReactNode;
  if (page.page === "overview") {
    routeContent = (
      <div className="file-overview-page">
        <StructureEntrypoints overview={overview} onNavigate={onNavigate} />
        <OverviewPanel overview={overview} />
      </div>
    );
  } else if (page.page === "schema") {
    routeContent = (
      <SchemaTree
        schema={overview.schema}
        height={tableHeight}
        scrollTop={tableScroll}
        onScrollTopChange={rememberTableScroll}
        onOpenField={(field) => onNavigate({
          root: "file",
          file: parquetRoute({ page: "schema-field", fieldId: field.id }),
        })}
      />
    );
  } else if (page.page === "schema-field") {
    const trace = findSchemaTrace(overview.schema, page.fieldId);
    routeContent = trace
      ? <SchemaFieldPage trace={trace} onNavigate={onNavigate} />
      : <MissingRoute message={t("route.fieldMissing")} />;
  } else if (page.page === "row-groups") {
    routeContent = (
      <RowGroupTable
        data={data}
        ui={ui}
        actions={actions}
        height={tableHeight}
        scrollTop={tableScroll}
        onScrollTopChange={rememberTableScroll}
      />
    );
  } else {
    const group = data.rowGroups.find((item) => item.ordinal === page.rowGroup);
    if (!group) {
      routeContent = <MissingRoute message={t("route.readingRowGroup")} />;
    } else if (page.page === "row-group") {
      routeContent = (
        <div className="native-detail-page is-table-stack">
          <RowGroupDetails
            group={group}
            showColumnsAction={false}
            actions={actions}
            embedded
          />
          <ColumnChunkTable
            data={data}
            ui={ui}
            actions={actions}
            height={tableHeight}
            scrollTop={tableScroll}
            onScrollTopChange={rememberTableScroll}
          />
        </div>
      );
    } else {
      const column = data.columnChunks[page.rowGroup]?.items.find(
        (item) => item.ordinal === page.column,
      );
      if (!column) {
        routeContent = <MissingRoute message={t("route.readingColumnChunk")} />;
      } else {
        const pages = data.pages[parquetPageCollectionKey(
          page.rowGroup,
          page.column,
        )];
        if (page.page === "column-chunk") {
          routeContent = (
            <div className="native-detail-page is-column-page-stack">
              <ColumnChunkDetails chunk={column} embedded />
              <ParquetPageTable
                page={pages}
                ui={ui}
                actions={actions}
                height={tableHeight}
                scrollTop={tableScroll}
                onScrollTopChange={rememberTableScroll}
              />
            </div>
          );
        } else {
          const parquetPage = pages?.items.find(
            (item) => item.ordinal === page.parquetPage,
          );
          if (!parquetPage) {
            routeContent = <MissingRoute message={t("route.readingPage")} />;
          } else if (page.page === "page-stored-payload") {
            routeContent = (
              <StoredPayloadRoute
                ownerKey={session.tab.tabId}
                subjectKey={subjectKey}
                page={parquetPage}
                detailState={data.pageDetail}
                onBack={() => onNavigate(routeToParquetLevel(route, {
                  page: "page",
                  rowGroup: page.rowGroup,
                  column: page.column,
                  parquetPage: page.parquetPage,
                }))}
              />
            );
          } else {
            routeContent = (
              <div className="native-detail-page">
                <ParquetPageDetails
                  ownerKey={session.tab.tabId}
                  subjectKey={subjectKey}
                  page={parquetPage}
                  columnPath={column.path}
                  embedded
                />
                <InlineParquetPageDetail
                  ownerKey={session.tab.tabId}
                  subjectKey={subjectKey}
                  page={parquetPage}
                  detailState={data.pageDetail}
                  onOpenStoredPayload={() => onNavigate(routeToParquetLevel(route, {
                    page: "page-stored-payload",
                    rowGroup: page.rowGroup,
                    column: page.column,
                    parquetPage: page.parquetPage,
                  }))}
                  onRetry={() => void actions.loadParquetPageDetail(
                    page.rowGroup,
                    page.column,
                    page.parquetPage,
                  )}
                />
              </div>
            );
          }
        }
      }
    }
  }

  // Every Parquet level has readable rows, so the scope is never absent here.
  if (!previewScope) return routeContent;
  return (
    <ParquetRoutePage
      scope={previewScope}
      ui={ui}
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
      {routeContent}
    </ParquetRoutePage>
  );
}


/**
 * The Paimon-native chain: overview, snapshot, schema, manifests, one manifest,
 * one data file, and — when the validated walk authorized that file — the
 * existing Parquet level views nested inside the same Tab.
 */
function PaimonRouteView({
  session,
  data,
  actions,
  tableScroll,
  rememberTableScroll,
  onNavigate,
}: {
  session: InspectionSessionBinding;
  data: PaimonInspectorData;
  actions: PaimonInspectorActions;
  tableScroll: number;
  rememberTableScroll(value: number): void;
  onNavigate(route: InspectionRoute): void;
}) {
  const { t } = useI18n();
  const { route, ui } = session;
  if (route.root !== "file") return null;
  const page = route.file.kind === "paimonTable" ? route.file.page : null;
  const overview = data.overview;
  if (!page || !overview) return null;
  const tableHeight = "fill";

  // Above a data file there are no rows to read in place: the table's rows come
  // from merging its files, which is what Query is for.
  const atTableLevel = (content: ReactNode) => content;

  if (page.page === "overview") {
    return atTableLevel(
      <div className="file-overview-page">
        <PaimonEntrypoints overview={overview} onNavigate={onNavigate} />
        <PaimonOverviewPanel overview={overview} />
      </div>,
    );
  }
  if (page.page === "snapshot") {
    return atTableLevel(<PaimonSnapshotPanel overview={overview} />);
  }
  if (page.page === "schema") {
    return atTableLevel(<PaimonSchemaTable overview={overview} />);
  }
  if (page.page === "manifests") {
    return atTableLevel(
      <div className="native-detail-page">
        <ContainmentNotice containment={overview.containment} />
        <PaimonManifestTable
          data={data}
          ui={ui}
          actions={actions}
          height={tableHeight}
          scrollTop={tableScroll}
          onScrollTopChange={rememberTableScroll}
        />
      </div>,
    );
  }
  if (page.page === "manifest") {
    return atTableLevel(
      <PaimonManifestEntryTable
        data={data}
        ui={ui}
        actions={actions}
        manifest={page.manifest}
        height={tableHeight}
        scrollTop={tableScroll}
        onScrollTopChange={rememberTableScroll}
      />,
    );
  }

  const entry = data.manifestEntries[page.manifest]?.items.find(
    (item) => item.ordinal === page.entry,
  );
  if (!entry) return <MissingRoute message={t("route.readingRowGroup")} />;

  // The nested levels genuinely are Parquet levels; there is no Parquet
  // overview, because the subject is a file inside a table rather than a
  // standalone Target.
  const nested: ParquetInspectorData | null = data.nested
    ? {
        targetKind: "parquetFile",
        overview: null,
        ...data.nested,
        pageDetail: data.pageDetail,
        preview: data.preview,
        query: data.query,
      }
    : null;
  const within = addressedParquetPage(route);
  const subjectKey = addressedParquetSubjectKey(route);
  // A data file the walk refused, or one whose format this slice cannot open,
  // has no readable rows, so it gets no preview control rather than one that
  // would always fail.
  // A data file the walk did not authorize has no readable rows; the Data file
  // panel already says why, so the page shows its structure without a control.
  const scope = entry.drillIn.status === "available"
    && within?.page !== "page-stored-payload"
    ? parquetPreviewScopeForFileRoute(within ?? { page: "overview" })
    : null;
  const content = dataFileRouteContent({
    entry,
    nested,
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
    <ParquetRoutePage
      scope={scope}
      ui={ui}
      actions={actions}
      introspect={within?.page === "page"
        ? {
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
    </ParquetRoutePage>
  );
}

/** The structural content at a data file, before the preview shell wraps it. */
function dataFileRouteContent({
  entry,
  nested,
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
  entry: PaimonManifestEntry;
  nested: ParquetInspectorData | null;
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
  if (!within || !nested) {
    return (
      <div className="native-detail-page">
        <PaimonDataFilePanel entry={entry} actions={actions} />
        {nested && (
          <RowGroupTable
            data={nested}
            ui={ui}
            actions={actions}
            height={tableHeight}
            scrollTop={tableScroll}
            onScrollTopChange={rememberTableScroll}
          />
        )}
      </div>
    );
  }

  if (within.page === "row-groups" || within.page === "overview") {
    return (
      <RowGroupTable
        data={nested}
        ui={ui}
        actions={actions}
        height={tableHeight}
        scrollTop={tableScroll}
        onScrollTopChange={rememberTableScroll}
      />
    );
  }
  const group = nested.rowGroups.find(
    (item) => item.ordinal === rowGroupOf(within),
  );
  if (!group) return <MissingRoute message={t("route.readingRowGroup")} />;
  if (within.page === "row-group") {
    return (
      <div className="native-detail-page is-table-stack">
        <RowGroupDetails
          group={group}
          showColumnsAction={false}
          actions={actions}
          embedded
        />
        <ColumnChunkTable
          data={nested}
          ui={ui}
          actions={actions}
          height={tableHeight}
          scrollTop={tableScroll}
          onScrollTopChange={rememberTableScroll}
        />
      </div>
    );
  }
  if (
    within.page === "column-chunk"
    || within.page === "page"
    || within.page === "page-stored-payload"
  ) {
    const column = nested.columnChunks[within.rowGroup]?.items.find(
      (item) => item.ordinal === within.column,
    );
    if (!column) return <MissingRoute message={t("route.readingColumnChunk")} />;
    const pages = nested.pages[parquetPageCollectionKey(
      within.rowGroup,
      within.column,
    )];
    if (within.page === "column-chunk") {
      return (
        <div className="native-detail-page is-column-page-stack">
          <ColumnChunkDetails chunk={column} embedded />
          <ParquetPageTable
            page={pages}
            ui={ui}
            actions={actions}
            height={tableHeight}
            scrollTop={tableScroll}
            onScrollTopChange={rememberTableScroll}
          />
        </div>
      );
    }
    const parquetPage = pages?.items.find(
      (item) => item.ordinal === within.parquetPage,
    );
    if (!subjectKey) return <MissingRoute message={t("route.readingPage")} />;
    if (!parquetPage) return <MissingRoute message={t("route.readingPage")} />;
    if (within.page === "page-stored-payload") {
      return (
        <StoredPayloadRoute
          ownerKey={ownerKey}
          subjectKey={subjectKey}
          page={parquetPage}
          detailState={nested.pageDetail}
          onBack={() => onNavigate(routeToParquetLevel(route, {
            page: "page",
            rowGroup: within.rowGroup,
            column: within.column,
            parquetPage: within.parquetPage,
          }))}
        />
      );
    }
    return (
      <div className="native-detail-page">
        <ParquetPageDetails
          ownerKey={ownerKey}
          subjectKey={subjectKey}
          page={parquetPage}
          columnPath={column.path}
          embedded
        />
        <InlineParquetPageDetail
          ownerKey={ownerKey}
          subjectKey={subjectKey}
          page={parquetPage}
          detailState={nested.pageDetail}
          onOpenStoredPayload={() => onNavigate(routeToParquetLevel(route, {
            page: "page-stored-payload",
            rowGroup: within.rowGroup,
            column: within.column,
            parquetPage: within.parquetPage,
          }))}
          onRetry={() => void actions.loadParquetPageDetail(
            within.rowGroup,
            within.column,
            within.parquetPage,
          )}
        />
      </div>
    );
  }
  return <PaimonDataFilePanel entry={entry} actions={actions} />;
}

function rowGroupOf(page: ParquetFileRoute): number {
  return page.page === "row-group"
    || page.page === "column-chunk"
    || page.page === "page"
    || page.page === "page-stored-payload"
    ? page.rowGroup
    : -1;
}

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
 * Page Detail is a lazy local section of the current physical Page. The
 * toolbar action admits its request; rendering this section never starts I/O.
 * Stored payload is the one typed child route and reuses the retained sample.
 */
function InlineParquetPageDetail({
  ownerKey,
  subjectKey,
  page,
  detailState,
  onOpenStoredPayload,
  onRetry,
}: {
  ownerKey: string;
  subjectKey: string;
  page: ParquetPage;
  detailState: InspectionPageDetailState | null;
  onOpenStoredPayload(): void;
  onRetry(): void;
}) {
  const { t } = useI18n();
  const matchingDetail = matchingParquetPageDetailState(
    detailState,
    page,
    subjectKey,
  );

  if (matchingDetail?.loading) {
    return (
      <WorkbenchLoadingState
        className="is-page-detail"
        title={t("introspect.loadingTitle")}
        message={t("introspect.loadingMessage")}
      />
    );
  }
  if (!matchingDetail) return null;
  if (matchingDetail.error) {
    return (
      <div className="page-detail-state is-error" role="alert">
        <WorkbenchIcon name="error" />
        <strong>{t("pages.detailFailed")}</strong>
        <p>{matchingDetail.error}</p>
        <DataActionButton
          kind="introspect"
          busy={false}
          onInvoke={onRetry}
        />
      </div>
    );
  }
  if (!matchingDetail.data) {
    return (
      <div className="page-detail-state" role="status">
        <WorkbenchIcon name="introspect" />
        <strong>{t("introspect.unavailableTitle")}</strong>
        <p>{t("introspect.unavailableMessage")}</p>
        <DataActionButton
          kind="introspect"
          busy={false}
          onInvoke={onRetry}
        />
      </div>
    );
  }

  return (
    <section
      className="parquet-page-inline-detail"
      aria-label={t("pages.detailTitle", {
        ordinal: page.ordinal,
        kind: matchingDetail.data.header.kind,
      })}
    >
      <ParquetPageDetailEvidence
        ownerKey={ownerKey}
        subjectKey={subjectKey}
        detail={matchingDetail.data}
        page={page}
        onInspectStoredBytes={onOpenStoredPayload}
        showDecodedEntries={false}
        embedded
      />
    </section>
  );
}

function StoredPayloadRoute({
  ownerKey,
  subjectKey,
  page,
  detailState,
  onBack,
}: {
  ownerKey: string;
  subjectKey: string;
  page: ParquetPage;
  detailState: InspectionPageDetailState | null;
  onBack(): void;
}) {
  const { t } = useI18n();
  const matchingDetail = matchingParquetPageDetailState(
    detailState,
    page,
    subjectKey,
  );
  if (!matchingDetail?.data) {
    return (
      <div className="page-detail-state" role="status">
        <WorkbenchIcon name="pageData" />
        <strong>{t("introspect.bytesUnavailableTitle")}</strong>
        <p>{t("introspect.bytesUnavailableMessage")}</p>
        <button type="button" onClick={onBack}>{t("pages.byteViewerBack")}</button>
      </div>
    );
  }
  return (
    <ByteSampleView
      evidence={storedByteSample(matchingDetail.data, t)}
      returnFocusId={pageStoredBytesTriggerId(parquetPageDetailIdentity(
        ownerKey,
        subjectKey,
        page,
      ))}
      onBack={onBack}
    />
  );
}

function PaimonEntrypoints({
  overview,
  onNavigate,
}: {
  overview: Extract<
    NonNullable<PaimonInspectorData["overview"]>,
    { targetKind: "paimonTable" }
  >;
  onNavigate(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();
  const destinations: Array<{
    key: string;
    route: InspectionRoute;
    icon: WorkbenchIconName;
    tone: string;
    label: string;
    detail: string;
  }> = [
    {
      key: "snapshot",
      route: { root: "file", file: paimonRoute({ page: "snapshot" }) },
      icon: "snapshot",
      tone: "snapshot",
      label: t("paimon.snapshotTitle"),
      detail: overview.snapshotId === undefined
        ? t("paimon.noSnapshot")
        : `#${formats.number(overview.snapshotId)}`,
    },
    {
      key: "schema",
      route: { root: "file", file: paimonRoute({ page: "schema" }) },
      icon: "schema",
      tone: "schema",
      label: t("paimon.schemaTitle"),
      detail: t("file.schemaSummary", {
        count: formats.number(overview.fields.length),
      }),
    },
    {
      key: "manifests",
      route: { root: "file", file: paimonRoute({ page: "manifests" }) },
      icon: "manifest",
      tone: "manifest",
      label: t("paimon.manifestsTitle"),
      detail: formats.number(overview.manifestCount),
    },
    {
      key: "query",
      route: { root: "query" },
      icon: "query",
      tone: "query",
      label: t("nav.query"),
      detail: t(overview.query.status === "enabled"
        ? "paimon.queryReady"
        : "paimon.queryDisabled"),
    },
  ];
  return (
    <section
      className="structure-entrypoints"
      aria-labelledby="structure-entrypoints-title"
    >
      <div>
        <span className="eyebrow">{t("paimon.nativeStructure")}</span>
        <h2 id="structure-entrypoints-title">{t("file.browseStructure")}</h2>
      </div>
      <div className="structure-entrypoints__grid">
        {destinations.map((item) => (
          <button
            type="button"
            className={`is-${item.tone}`}
            key={item.key}
            onClick={() => onNavigate(item.route)}
          >
            <span className="structure-entrypoints__icon">
              <WorkbenchIcon name={item.icon} />
            </span>
            <strong>{item.label}</strong>
            <small>{item.detail}</small>
            <WorkbenchIcon name="chevron" />
          </button>
        ))}
      </div>
    </section>
  );
}

/** The column paths a target's query surface exposes, for SQL completion. */
function queryCompletionFields(data: InspectionSessionBinding["data"]): string[] {
  if (data.targetKind === "parquetFile") {
    return sqlCompletionFields(data.overview?.schema ?? []);
  }
  return data.overview?.fields.map((field) => field.name) ?? [];
}

/**
 * The route shell, shown only where this page's own data can be read.
 *
 * A control that cannot do what it says is worse than no control, so a route
 * with no readable rows renders its content without one rather than offering a
 * dead button or redirecting somewhere else.
 */
function ParquetRoutePage({
  scope,
  ui,
  actions,
  introspect,
  children,
}: {
  scope: ParquetPreviewScope;
  ui: InspectionSessionBinding["ui"];
  actions: InspectionSessionBinding["actions"];
  introspect?: {
    busy: boolean;
    onInvoke(): void;
  };
  children: ReactNode;
}) {
  const { t } = useI18n();
  const loading = ui.busy === "preview";
  return (
    <div className="parquet-route-page">
      <div className="parquet-route-page__toolbar">
        <div className="parquet-route-page__copy">
          <span className="eyebrow">{t(introspect
            ? "pages.actionsKicker"
            : "preview.routeKicker")}</span>
          <p>{t(introspect ? "pages.actionsHelp" : "preview.routeHelp")}</p>
        </div>
        <div className="parquet-route-page__actions">
          <DataActionButton
            kind="preview"
            busy={loading}
            disabled={ui.busy !== null && !loading}
            onInvoke={() => void actions.loadPreview(scope, 0)}
          />
          {introspect && (
            <DataActionButton
              kind="introspect"
              busy={introspect.busy}
              disabled={ui.busy === "opening" || ui.busy === "query"}
              onInvoke={introspect.onInvoke}
            />
          )}
        </div>
      </div>
      <div className="parquet-route-page__content">{children}</div>
    </div>
  );
}

function StructureEntrypoints({
  overview,
  onNavigate,
}: {
  overview: ParquetFileOverview;
  onNavigate(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();
  return (
    <section
      className="structure-entrypoints"
      aria-labelledby="structure-entrypoints-title"
    >
      <div>
        <span className="eyebrow">{t("file.nativeStructure")}</span>
        <h2 id="structure-entrypoints-title">{t("file.browseStructure")}</h2>
      </div>
      <div className="structure-entrypoints__grid">
        <button
          type="button"
          className="is-schema"
          onClick={() => onNavigate({
            root: "file",
            file: parquetRoute({ page: "schema" }),
          })}
        >
          <span className="structure-entrypoints__icon">
            <WorkbenchIcon name="schema" />
          </span>
          <strong>{t("nav.schema")}</strong>
          <small>{t("file.schemaSummary", {
            count: formats.number(overview.leafColumnCount),
          })}</small>
          <WorkbenchIcon name="chevron" />
        </button>
        <button
          type="button"
          className="is-row-groups"
          onClick={() => onNavigate({
            root: "file",
            file: parquetRoute({ page: "row-groups" }),
          })}
        >
          <span className="structure-entrypoints__icon">
            <WorkbenchIcon name="rowGroup" />
          </span>
          <strong>{t("nav.rowGroups")}</strong>
          <small>{t("file.rowGroupSummary", {
            count: formats.number(overview.rowGroupCount),
          })}</small>
          <WorkbenchIcon name="chevron" />
        </button>
      </div>
    </section>
  );
}

function SchemaFieldPage({
  trace,
  onNavigate,
}: {
  trace: SchemaField[];
  onNavigate(route: InspectionRoute): void;
}) {
  const { t } = useI18n();
  const field = trace.at(-1)!;
  return (
    <div className="native-detail-page">
      <Panel
        title={field.name}
        subtitle={t("file.schemaFieldNative")}
        surface="metadata"
        actions={<Tag tone="accent">{field.repetition}</Tag>}
      >
        <DefinitionRows rows={[
          [t("schema.fieldPath"), trace.map((item) => item.name).join(".")],
          [t("schema.logicalType"), (
            <StorageTypeTag value={field.logicalType} layer="logical" />
          )],
          [t("schema.physicalType"), (
            <StorageTypeTag value={field.physicalType} layer="physical" />
          )],
          [t("schema.repetition"), field.repetition],
          [t("schema.fieldId"), field.fieldId ?? "—"],
        ]} />
      </Panel>
      {Boolean(field.children?.length) && (
        <Panel
          title={t("file.childFields")}
          subtitle={t("file.childFieldsSummary", {
            count: field.children?.length ?? 0,
          })}
          surface="metadata"
        >
          <div className="child-field-list">
            {field.children?.map((child) => (
              <button
                type="button"
                key={child.id}
                onClick={() => onNavigate({
                  root: "file",
                  file: parquetRoute({ page: "schema-field", fieldId: child.id }),
                })}
              >
                <span>{child.name}</span>
                <StorageTypeTag value={child.logicalType} layer="logical" />
                <i aria-hidden="true">›</i>
              </button>
            ))}
          </div>
        </Panel>
      )}
    </div>
  );
}

function RunSummary({
  query,
  onNavigate,
}: {
  query: QueryResult | null;
  onNavigate(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();
  if (!query) {
    return (
      <Panel title={t("run.emptyTitle")}>
        <div className="run-empty-state">
          <span aria-hidden="true">▷</span>
          <p>{t("run.emptyMessage")}</p>
          <button type="button" onClick={() => onNavigate({ root: "query" })}>
            {t("run.openQuery")}
          </button>
        </div>
      </Panel>
    );
  }
  const destinations: Array<{
    page: "plans" | "arrow";
    label: string;
    detail: string;
    glyph: string;
  }> = [
    {
      page: "plans",
      label: t("nav.plans"),
      detail: t("run.planSummary", { count: query.planEvidence.artifacts.length }),
      glyph: "⌘",
    },
    {
      page: "arrow",
      label: t("nav.arrow"),
      detail: t("run.arrowSummary", {
        captured: query.batches.length,
        total: query.totalBatches,
      }),
      glyph: "→",
    },
  ];
  return (
    <div className="run-overview-page">
      <Panel
        title={t("run.summaryTitle")}
        subtitle={query.runId}
        presentation="editorSection"
        actions={(
          <Tag tone="positive">
            {t("nav.completed", { duration: formats.duration(query.durationMs) })}
          </Tag>
        )}
      >
        <div className="run-kpi-strip">
          <RunKpi label={t("run.duration")} value={formats.duration(query.durationMs)} />
          <RunKpi label={t("run.rows")} value={formats.number(query.totalRows)} />
          <RunKpi label={t("run.batches")} value={formats.number(query.totalBatches)} />
          <RunKpi
            label={t("run.artifacts")}
            value={formats.number(query.planEvidence.artifacts.length)}
          />
        </div>
        <SqlHighlightedCode className="run-sql-evidence" value={query.sql} />
      </Panel>
      <div className="run-destination-grid">
        {destinations.map((item) => (
          <button
            type="button"
            key={item.page}
            onClick={() => onNavigate({ root: "run", page: item.page })}
          >
            <span aria-hidden="true">{item.glyph}</span>
            <strong>{item.label}</strong>
            <small>{item.detail}</small>
            <i aria-hidden="true">›</i>
          </button>
        ))}
      </div>
    </div>
  );
}

function RunKpi({ label, value }: { label: string; value: string }) {
  return <div><span>{label}</span><strong>{value}</strong></div>;
}

function MissingRoute({ message }: { message: string }) {
  const { t } = useI18n();
  return (
    <Panel title={t("file.nativeStructure")}>
      <div className="route-loading">{message}</div>
    </Panel>
  );
}
