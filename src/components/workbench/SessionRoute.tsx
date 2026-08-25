import {
  memo,
  useCallback,
  useLayoutEffect,
  useRef,
  type ReactNode,
} from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type {
  AvroFileRoute,
  InspectionRoute,
  InspectionPageDetailState,
  InspectionSessionBinding,
  OrcInspectorData,
  AvroInspectorData,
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
  ParquetPreviewScope,
  QueryResult,
  RunRoutePage,
  SchemaField,
} from "../../types";
import {
  addressedParquetPage,
  addressedParquetSubjectKey,
  avroRoute,
  inspectionRouteKey,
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
  PAIMON_ACCOUNT_PAGE_LIMIT,
} from "../../workbench/paimonCurrentRevisionState";
import { paimonDataFileRevealPathForRoute } from "../paimon/paimonInformationArchitecture";
import {
  parquetPageCollectionKey,
  parquetPreviewScopeForFileRoute,
} from "../../workbench/previewScope";
import { findSchemaTrace } from "../../workbench/schemaTrace";
import {
  ColumnChunkTable,
  OverviewPanel,
  RowGroupTable,
  SchemaTree,
} from "../parquet/ParquetStructureViews";
import {
  ArrowPanel,
  QueryEditor,
} from "../query/QueryViews";
import { Panel } from "../primitives/Panel";
import { DataActionButton } from "../primitives/DataActionButton";
import { DrillLink } from "../primitives/DrillLink";
import { OverviewMetricStrip } from "../primitives/OverviewMetrics";
import { StructureLedger } from "../primitives/StructureLedger";
import type { EvidenceRow } from "../primitives/structureEvidence";
import { Tag } from "../primitives/Tag";
import { SqlHighlightedCode, sqlCompletionFields } from "../sql-editor/SqlEditor";
import { StorageTypeTag } from "../primitives/StorageSemantics";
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
  PaimonOverviewPanel,
  PaimonSchemaTable,
  PaimonSnapshotPanel,
  type PaimonOverviewRevisionDestination,
} from "../paimon/PaimonStructureViews";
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
  PaimonAccountPageView,
  PaimonCapabilitiesView,
  PaimonCurrentRevisionView,
  PaimonDataFileIdentityPanel,
  PaimonRawValueWindowView,
} from "../paimon/PaimonCurrentRevisionViews";
import type { ViewportHeight } from "../table/VirtualTable";
import { PlanPane } from "../plan/PlanPane";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";
import { WorkbenchLoadingState } from "./WorkbenchLoadingState";
import {
  inspectorBusyMessageKey,
  type InspectorBusyToken,
} from "./inspectorBusyLabels";
import {
  useWorkbenchActions,
  useWorkbenchPane,
  type WorkbenchScrollMemory,
} from "./WorkbenchProjectionContext";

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
  if (route.root === "run") return runRouteHeightMode(route.page);
  if (route.file.kind === "paimonTable") {
    return paimonRouteHeightMode(route.file.page);
  }
  if (route.file.kind === "orcFile") return orcRouteHeightMode(route.file.page);
  if (route.file.kind === "avroFile") return avroRouteHeightMode(route.file.page);
  if (route.file.kind === "csvFile") return "flow";
  return parquetLevelHeightMode(parquetRoutePage(route.file));
}

function runRouteHeightMode(page: RunRoutePage): RouteHeightMode {
  switch (page) {
    case "summary":
    case "query-scan-account":
      return "flow";
    case "plans":
    case "results":
    case "arrow":
      return "fill";
  }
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
    // The Schema table sizes to its own row count rather than filling the
    // page, so the route must not hand it a height to stretch into.
    case "schema":
      return "flow";
    case "current-revision":
      return "flow";
    case "capabilities":
      return "flow";
    case "data-files":
    case "manifests":
    case "manifest":
    case "manifest-entry":
    case "layout":
    case "changelog":
    case "index":
    case "deletion-vector":
      // Phase 1 Account pages own bounded ordinary rows rather than a
      // height-measured VirtualTable. Let them wrap their evidence and raw
      // inspector instead of stretching a short ledger across the Editor.
      return "flow";
    case "data-file":
      if (page.within) return parquetLevelHeightMode(page.within);
      if (page.physical?.kind === "orcFile") {
        return withPaimonIdentityPanel(orcRouteHeightMode(page.physical.page));
      }
      if (page.physical?.kind === "avroFile") {
        return withPaimonIdentityPanel(avroRouteHeightMode(page.physical.page));
      }
      return "stack-fill";
  }
}

/**
 * A format-native `fill` collection owns a standalone file's whole Editor.
 * Inside Paimon it follows the retained Data File Identity panel, so the
 * Session scroll owner must be allowed to carry the composed stack instead of
 * clipping everything beyond the viewport-sized fill track.
 */
function withPaimonIdentityPanel(mode: RouteHeightMode): RouteHeightMode {
  return mode === "fill" ? "stack-fill" : mode;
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

function orcRouteHeightMode(page: import("../../types").OrcFileRoute): RouteHeightMode {
  if (page.page === "schema" || page.page === "stripes") return "fill";
  if (page.page === "stripe" || page.page === "column") return "stack-fill";
  return "flow";
}

function orcCollectionHeight(page: import("../../types").OrcFileRoute): ViewportHeight {
  return page.page === "schema" || page.page === "stripes"
    ? "fill"
    : 354;
}

function avroRouteHeightMode(page: import("../../types").AvroFileRoute): RouteHeightMode {
  return page.page === "schema" || page.page === "blocks" ? "fill" : "flow";
}

function avroCollectionHeight(page: import("../../types").AvroFileRoute): ViewportHeight {
  return page.page === "schema" || page.page === "blocks" ? "fill" : 354;
}

/**
 * Which reads replace the route body rather than run beside it. A structure
 * read has nothing to show until it lands; Preview and Query own surfaces that
 * report their own progress, so taking the page away from them would hide
 * evidence the reader still has.
 */
function structureReadInProgress(
  busy: InspectionSessionBinding["ui"]["busy"],
): InspectorBusyToken | null {
  switch (busy) {
    case "opening":
    case "row-groups":
    case "columns":
    case "pages":
    case "manifests":
      return busy;
    default:
      return null;
  }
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
  const structureRead = route.root === "file" ? structureReadInProgress(ui.busy) : null;
  if (structureRead !== null) {
    return (
      <WorkbenchLoadingState
        className="is-structure"
        title={t("route.loadingTitle")}
        message={t(inspectorBusyMessageKey(structureRead))}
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
    if (route.page === "query-scan-account") {
      return <QueryScanAccountPanel query={data.query} />;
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
  if (
    data.targetKind === "orcFile"
    && actions.targetKind === "orcFile"
    && route.file.kind === "orcFile"
  ) {
    const orcPage = route.file.page;
    if (orcPage.page === "stream-stored-payload") {
      return (
        <OrcStoredPayloadView
          data={data}
          stripe={orcPage.stripe}
          stream={orcPage.stream}
          onBack={() => onNavigate({
            root: "file",
            file: orcRoute({
              page: "stream",
              stripe: orcPage.stripe,
              stream: orcPage.stream,
            }),
          })}
        />
      );
    }
    return (
      <StructureRoutePage
        scope={{ kind: "file" }}
        previewKind="wholeOrc"
        ui={ui}
        actions={actions}
        introspect={orcPage.page === "stream"
          ? {
              kind: "orcStream",
              busy: Boolean(
                data.streamDetail?.loading
                && data.streamDetail.stripe === orcPage.stripe
                && data.streamDetail.stream === orcPage.stream
              ),
              onInvoke: () => void actions.introspectOrcStream(
                orcPage.stripe,
                orcPage.stream,
              ),
            }
          : undefined}
      >
        <OrcStructureView
          data={data}
          actions={actions}
          route={orcPage}
          height={orcCollectionHeight(orcPage)}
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
          onOpenStoredPayload={orcPage.page === "stream"
            ? () => onNavigate({
                root: "file",
                file: orcRoute({
                  page: "stream-stored-payload",
                  stripe: orcPage.stripe,
                  stream: orcPage.stream,
                }),
              })
            : undefined}
        />
      </StructureRoutePage>
    );
  }
  if (
    data.targetKind === "avroFile"
    && actions.targetKind === "avroFile"
    && route.file.kind === "avroFile"
  ) {
    const avroPage = route.file.page;
    if (avroPage.page === "block-stored-payload") {
      return (
        <AvroStoredPayloadView
          data={data}
          block={avroPage.block}
          onBack={() => onNavigate({
            root: "file",
            file: avroRoute({ page: "block", block: avroPage.block }),
          })}
        />
      );
    }
    return (
      <StructureRoutePage
        scope={{ kind: "file" }}
        previewKind="wholeFile"
        ui={ui}
        actions={actions}
        introspect={avroPage.page === "block"
          ? {
              kind: "avroBlock",
              busy: Boolean(
                data.blockDetail?.loading
                && data.blockDetail.block === avroPage.block
              ),
              onInvoke: () => void actions.introspectAvroBlock(avroPage.block),
            }
          : undefined}
      >
        <AvroStructureView
          data={data}
          actions={actions}
          route={avroPage}
          height={avroCollectionHeight(avroPage)}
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
          onOpenStoredPayload={avroPage.page === "block"
            ? () => onNavigate({
                root: "file",
                file: avroRoute({
                  page: "block-stored-payload",
                  block: avroPage.block,
                }),
              })
            : undefined}
          onSchemaPageChange={actions.loadAvroSchemaPage}
          onBlockPageChange={actions.loadAvroBlockPage}
        />
      </StructureRoutePage>
    );
  }
  if (
    data.targetKind === "csvFile"
    && actions.targetKind === "csvFile"
    && route.file.kind === "csvFile"
  ) {
    return (
      <StructureRoutePage
        scope={{ kind: "file" }}
        previewKind="wholeFile"
        ui={ui}
        actions={actions}
      >
        <CsvStructureView data={data} route={route.file.page} />
      </StructureRoutePage>
    );
  }
  if (data.targetKind !== "parquetFile" || actions.targetKind !== "parquetFile") return null;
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
      // No separate row of entry cards: the Row groups and Leaf columns metrics
      // already carry those counts, so they carry the way in too.
      <div className="file-overview-page">
        <OverviewPanel
          overview={overview}
          onOpenSchema={() => onNavigate({
            root: "file",
            file: parquetRoute({ page: "schema" }),
          })}
          onOpenRowGroups={() => onNavigate({
            root: "file",
            file: parquetRoute({ page: "row-groups" }),
          })}
        />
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
      : (
          <AbsentRoute
            icon="schema"
            title={t("route.fieldMissingTitle")}
            message={t("route.fieldMissing")}
          />
        );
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
      routeContent = <MissingRoute title={t("route.loadingTitle")} message={t("route.readingRowGroup")} />;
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
        routeContent = <MissingRoute title={t("route.loadingTitle")} message={t("route.readingColumnChunk")} />;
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
            routeContent = <MissingRoute title={t("route.loadingTitle")} message={t("route.readingPage")} />;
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
    <StructureRoutePage
      scope={previewScope}
      ui={ui}
      actions={actions}
      introspect={page.page === "page"
        ? {
            kind: "parquetPage",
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
  const sessionProjection = (data as PaimonInspectorData & {
    sessionProjection?: PaimonInspectorData["sessionProjection"];
  }).sessionProjection;
  const tableHeight = "fill";
  const retainedJson = (kind: "snapshotJson" | "schemaJson") => {
    const projection = data.sessionProjection;
    if (!projection) return undefined;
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

  // Above a data file there are no rows to read in place: the table's rows come
  // from merging its files, which is what Query is for.
  const atTableLevel = (content: ReactNode) => content;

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
  const drills: PaimonAccountDrills = {
    openManifestOccurrence: (item) => onNavigate(routeForPaimonManifestOccurrence(item)),
    openManifestArtifact: (item) => void actions.loadCurrentRevisionPage({
      kind: "manifestEntries",
      parent: {
        kind: "manifestArtifact",
        manifestArtifactReference: item.manifestArtifactReference,
      },
      offset: 0,
      limit: PAIMON_ACCOUNT_PAGE_LIMIT,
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
    openDataFileIdentity: (item) => onNavigate(
      routeForPaimonDataFileIdentity(
        item,
        accountRequest,
        paimonDataFileRevealPathForRoute(route),
      ),
    ),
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
    openChangelogEntry: (item) => onNavigate(
      routeForPaimonChangelogEntry(item, accountRequest),
    ),
    openIndexEntry: (item) => onNavigate(routeForPaimonIndexEntry(item)),
    openDeletionVector: (item) => onNavigate(
      routeForPaimonDeletionVector(
        item,
        accountRequest,
        paimonIndexLabelForRoute(route, item.indexEntryReference),
      ),
    ),
    revealDataFileIdentity: (reference, source) => void actions.revealDataFileIdentity(
      reference,
      paimonDataFileRevealPathForRoute(route, source),
    ),
  };
  const openSection = (key: PaimonCurrentRevisionSectionKey) => {
    const destination = routeForPaimonCurrentRevisionSection(key);
    if (destination) onNavigate(destination);
  };
  const openOverviewRevisionDestination = (
    destination: PaimonOverviewRevisionDestination,
  ) => {
    switch (destination) {
      case "currentRevision":
        onNavigate({
          root: "file",
          file: paimonRoute({ page: "current-revision" }),
        });
        return;
      case "snapshot":
        onNavigate({ root: "file", file: paimonRoute({ page: "snapshot" }) });
        return;
      case "schema":
        onNavigate({ root: "file", file: paimonRoute({ page: "schema" }) });
        return;
      case "manifests": openSection("manifestLedger"); return;
      case "dataFiles": openSection("activeFiles"); return;
      case "layout": openSection("layout"); return;
      case "changelog": openSection("changelog"); return;
      case "indexes": openSection("indexes");
    }
  };

  if (page.page === "overview") {
    return atTableLevel(
      // Same merge as the Parquet overview. Schema and Query keep their Outline
      // and Breadcrumb routes: no metric here names either of them, and giving
      // one a destination it does not describe would be worse than no shortcut.
      <div className="file-overview-page">
        <PaimonOverviewPanel
          overview={overview}
          currentRevision={sessionProjection?.currentRevision}
          onOpenRevisionDestination={openOverviewRevisionDestination}
        />
      </div>,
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
    if (!sessionProjection) return <MissingRoute title={t("route.loadingTitle")} message={t("paimon.currentRevisionUnavailable")} />;
    return atTableLevel(
      <PaimonCurrentRevisionView
        data={data}
        actions={actions}
        onOpenSnapshot={() => onNavigate({
          root: "file",
          file: paimonRoute({ page: "snapshot" }),
        })}
        onOpenSchema={() => onNavigate({
          root: "file",
          file: paimonRoute({ page: "schema" }),
        })}
        onOpenManifests={() => openSection("manifestLedger")}
        onOpenDataFiles={() => openSection("activeFiles")}
        onOpenLayout={() => openSection("layout")}
        onOpenChangelog={() => openSection("changelog")}
        onOpenIndexes={() => openSection("indexes")}
      />,
    );
  }
  if (page.page === "capabilities") {
    if (!sessionProjection) return <MissingRoute title={t("route.loadingTitle")} message={t("paimon.currentRevisionUnavailable")} />;
    return atTableLevel(
      <PaimonCapabilitiesView data={data} actions={actions} />,
    );
  }
  if (page.page !== "data-file") {
    if (!sessionProjection) return <MissingRoute title={t("route.loadingTitle")} message={t("paimon.currentRevisionUnavailable")} />;
    const accountPage = sessionProjection.currentRevisionPage;
    if (
      accountPage
      && paimonAccountRequestForRoute(route)
      && !paimonRouteMatchesAccountPage(route, accountPage)
    ) {
      return <MissingRoute title={t("route.loadingTitle")} message={t("paimon.accountPageLoading")} />;
    }
    return atTableLevel(
      <PaimonAccountPageView
        data={data}
        actions={actions}
        drills={drills}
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

  const identityPage = sessionProjection?.currentRevisionPage;
  const identity = identityPage?.kind === "dataFileIdentities"
    ? identityPage.items.find((item) => (
        item.dataFileIdentityReference === page.dataFileIdentityReference
      ))
    : undefined;
  if (!identity) {
    return <MissingRoute title={t("route.loadingTitle")} message={t("paimon.accountPageLoading")} />;
  }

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
  const nestedOrc: OrcInspectorData | null = data.nestedOrc
    ? {
        targetKind: "orcFile",
        overview: null,
        ...data.nestedOrc,
        query: data.query,
      }
    : null;
  const nestedAvro: AvroInspectorData | null = data.nestedAvro
    ? {
        targetKind: "avroFile",
        overview: null,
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
      : parquetPreviewScopeForFileRoute(within ?? { page: "overview" })
    : null;
  const content = dataFileRouteContent({
    identity,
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
      previewKind={physical?.kind === "orcFile"
        ? "wholeOrc"
        : physical?.kind === "avroFile"
          ? "wholeFile"
          : "scope"}
      ui={ui}
      actions={actions}
      introspect={within?.page === "page"
        ? {
            kind: "parquetPage",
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
          : orcStreamPage
          ? {
              kind: "orcStream",
              busy: Boolean(
                nestedOrc?.streamDetail?.loading
                && nestedOrc.streamDetail.stripe === orcStreamPage.stripe
                && nestedOrc.streamDetail.stream === orcStreamPage.stream
              ),
              onInvoke: () => void actions.introspectOrcStream(
                orcStreamPage.stripe,
                orcStreamPage.stream,
              ),
            }
          : avroBlockPage
            ? {
                kind: "avroBlock",
                busy: Boolean(
                  nestedAvro?.blockDetail?.loading
                  && nestedAvro.blockDetail.block === avroBlockPage.block
                ),
                onInvoke: () => void actions.introspectAvroBlock(
                  avroBlockPage.block,
                ),
              }
          : undefined}
    >
      {content}
    </StructureRoutePage>
  );
}

/** The structural content at a data file, before the preview shell wraps it. */
function dataFileRouteContent({
  identity,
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
  identity: PaimonDataFileIdentityItem;
  rawValueView: ReactNode;
  nested: ParquetInspectorData | null;
  nestedOrc: OrcInspectorData | null;
  nestedAvro: AvroInspectorData | null;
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
  const currentDataFilePage = route.root === "file"
    && route.file.kind === "paimonTable"
    && route.file.page.page === "data-file"
    ? route.file.page
    : null;
  const standaloneReference = identity.structureAvailability.status === "available"
    ? currentDataFilePage?.fileReference ?? identity.fileReference
    : null;
  const identityPanel = (
    <PaimonDataFileIdentityPanel
      identity={identity}
      actions={standaloneReference ? actions : undefined}
    />
  );
  if (physical?.kind === "orcFile") {
    if (physical.page.page === "stream-stored-payload") {
      const storedPage = physical.page;
      if (!currentDataFilePage) return <MissingRoute title={t("route.loadingTitle")} message={t("route.readingFile")} />;
      return (
        <div className="native-detail-page is-table-stack">
          {identityPanel}
          <OrcStoredPayloadView
            data={nestedOrc ?? {
              targetKind: "orcFile",
              overview: null,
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
            onBack={() => onNavigate({
              root: "file",
              file: paimonRoute({
                ...currentDataFilePage,
                within: null,
                physical: {
                  kind: "orcFile",
                  page: {
                    page: "stream",
                    stripe: storedPage.stripe,
                    stream: storedPage.stream,
                  },
                },
              }),
            })}
          />
        </div>
      );
    }
    const streamPage = physical.page.page === "stream" ? physical.page : null;
    return (
      <div className="native-detail-page is-table-stack">
        {identityPanel}
        {nestedOrc
          ? (
              <OrcStructureView
                data={nestedOrc}
                actions={actions}
                route={physical.page}
                height={orcCollectionHeight(physical.page)}
                scrollTop={tableScroll}
                onScrollTopChange={rememberTableScroll}
                onOpenStoredPayload={streamPage && currentDataFilePage
                  ? () => onNavigate({
                      root: "file",
                      file: paimonRoute({
                        ...currentDataFilePage,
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
          : <MissingRoute title={t("route.loadingTitle")} message={t("route.readingFile")} />}
      </div>
    );
  }
  if (physical?.kind === "avroFile") {
    if (physical.page.page === "block-stored-payload") {
      if (!currentDataFilePage) return <MissingRoute title={t("route.loadingTitle")} message={t("route.readingFile")} />;
      const storedPage = physical.page;
      return (
        <div className="native-detail-page is-table-stack">
          {identityPanel}
          <AvroStoredPayloadView
            data={nestedAvro ?? {
              targetKind: "avroFile",
              overview: null,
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
            onBack={() => onNavigate({
              root: "file",
              file: paimonRoute({
                ...currentDataFilePage,
                within: null,
                physical: {
                  kind: "avroFile",
                  page: { page: "block", block: storedPage.block },
                },
              }),
            })}
          />
        </div>
      );
    }
    const blockPage = physical.page.page === "block" ? physical.page : null;
    const navigateAvroPhysical = (page: AvroFileRoute) => {
      if (!currentDataFilePage) return;
      onNavigate({
        root: "file",
        file: paimonRoute({
          ...currentDataFilePage,
          within: null,
          physical: { kind: "avroFile", page },
        }),
      });
    };
    return (
      <div className="native-detail-page is-table-stack">
        {identityPanel}
        {nestedAvro
          ? (
              <AvroStructureView
                data={nestedAvro}
                actions={actions}
                route={physical.page}
                height={avroCollectionHeight(physical.page)}
                scrollTop={tableScroll}
                onScrollTopChange={rememberTableScroll}
                onOpenSchema={() => navigateAvroPhysical({ page: "schema" })}
                onOpenBlocks={() => navigateAvroPhysical({ page: "blocks" })}
                onOpenStoredPayload={blockPage
                  ? () => navigateAvroPhysical({
                      page: "block-stored-payload",
                      block: blockPage.block,
                    })
                  : undefined}
                onSchemaPageChange={actions.loadAvroSchemaPage}
                onBlockPageChange={actions.loadAvroBlockPage}
              />
            )
          : <MissingRoute title={t("route.loadingTitle")} message={t("route.readingFile")} />}
      </div>
    );
  }
  if (!within || !nested) {
    if (identity.fileFormat !== "parquet") return identityPanel;
    return (
      <div className="native-detail-page">
        <PaimonDataFileIdentityPanel identity={identity} actions={actions} />
        {rawValueView}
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
  if (!group) return <MissingRoute title={t("route.loadingTitle")} message={t("route.readingRowGroup")} />;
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
    if (!column) return <MissingRoute title={t("route.loadingTitle")} message={t("route.readingColumnChunk")} />;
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
    if (!subjectKey) return <MissingRoute title={t("route.loadingTitle")} message={t("route.readingPage")} />;
    if (!parquetPage) return <MissingRoute title={t("route.loadingTitle")} message={t("route.readingPage")} />;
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
  return (
    <>
      <PaimonDataFileIdentityPanel identity={identity} actions={actions} />
      {rawValueView}
    </>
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
        {/* The state this falls back from is the byte viewer, so its way back
          * is the byte viewer's own back control rather than a second grammar
          * for the same hop. */}
        <button
          type="button"
          className="byte-sample-view__back"
          onClick={onBack}
        >
          {t("pages.byteViewerBack")}
        </button>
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

/** The column paths a target's query surface exposes, for SQL completion. */
function queryCompletionFields(data: InspectionSessionBinding["data"]): string[] {
  if (data.targetKind === "parquetFile") {
    return sqlCompletionFields(data.overview?.schema ?? []);
  }
  if (data.targetKind === "paimonTable") {
    return data.overview?.fields.map((field) => field.name) ?? [];
  }
  if (data.targetKind === "avroFile") return [];
  if (data.targetKind === "csvFile") return data.overview?.fields ?? [];
  return data.schema?.items
    .map((field) => field.fieldName)
    .filter((name): name is string => Boolean(name)) ?? [];
}

/**
 * The route shell, shown only where this page's own data can be read.
 *
 * A control that cannot do what it says is worse than no control, so a route
 * with no readable rows renders its content without one rather than offering a
 * dead button or redirecting somewhere else.
 */
function StructureRoutePage({
  scope,
  previewKind = "scope",
  ui,
  actions,
  introspect,
  children,
}: {
  scope: ParquetPreviewScope;
  previewKind?: "scope" | "wholeOrc" | "wholeFile";
  ui: InspectionSessionBinding["ui"];
  actions: InspectionSessionBinding["actions"];
  introspect?: {
    kind: "parquetPage" | "orcStream" | "avroBlock";
    busy: boolean;
    onInvoke(): void;
  };
  children: ReactNode;
}) {
  const { t } = useI18n();
  const loading = ui.busy === "preview";
  return (
    <div className="data-route-page">
      <div className="data-route-page__toolbar">
        <div className="data-route-page__copy">
          <span className="eyebrow">{t(
            introspect?.kind === "orcStream"
              ? "orc.streamActionsKicker"
              : introspect?.kind === "avroBlock"
                ? "avro.blockActionsKicker"
                : introspect
                  ? "pages.actionsKicker"
                  : "preview.routeKicker",
          )}</span>
          <p>{t(
            introspect?.kind === "orcStream"
              ? "orc.streamActionsHelp"
              : introspect?.kind === "avroBlock"
                ? "avro.blockActionsHelp"
                : previewKind === "wholeOrc"
                  ? "orc.previewRouteHelp"
                  : previewKind === "wholeFile"
                    ? "preview.wholeFileHelp"
                    : introspect
                      ? "pages.actionsHelp"
                      : "preview.routeHelp",
          )}</p>
        </div>
        <div className="data-route-page__actions">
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
      <div className="data-route-page__content">{children}</div>
    </div>
  );
}

function SchemaFieldPage({
  trace,
  onNavigate,
}: {
  trace: SchemaField[];
  onNavigate(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();
  const field = trace.at(-1)!;
  const path = trace.map((item) => item.name).join(".");
  return (
    <div className="native-detail-page">
      <StructureLedger
        label={t("schema.fieldLedger", { path })}
        groups={[{
          id: "schema-field",
          icon: "schema",
          tone: "schema",
          title: field.name,
          subtitle: t("file.schemaFieldNative"),
          rows: [
            {
              term: t("schema.fieldPath"),
              rank: "lead",
              value: { kind: "code", value: path },
            },
            {
              term: t("schema.logicalType"),
              value: {
                kind: "rendered",
                label: field.logicalType,
                content: <StorageTypeTag value={field.logicalType} layer="logical" />,
              },
            },
            {
              term: t("schema.physicalType"),
              value: {
                kind: "rendered",
                label: field.physicalType,
                content: <StorageTypeTag value={field.physicalType} layer="physical" />,
              },
            },
            // Repetition is a declared property of the field, not a judgement
            // about it, so it reads as text — here and in the schema table,
            // which used to tone a raw Tag off the value and so implied
            // REQUIRED and OPTIONAL differ in standing.
            { term: t("schema.repetition"), value: { kind: "text", value: field.repetition } },
            {
              term: t("schema.fieldId"),
              rank: "trace",
              value: field.fieldId === undefined
                ? { kind: "missing", label: t("schema.fieldIdNotReported") }
                : { kind: "code", value: String(field.fieldId) },
            },
          ],
        }]}
      />
      {Boolean(field.children?.length) && (
        <Panel
          title={t("file.childFields")}
          subtitle={t("file.childFieldsSummary", {
            count: formats.number(field.children?.length ?? 0),
          })}
          surface="metadata"
        >
          <div className="child-field-list">
            {field.children?.map((child) => (
              <DrillLink
                key={child.id}
                aria-label={t("schema.openField", { path: `${path}.${child.name}` })}
                onClick={() => onNavigate({
                  root: "file",
                  file: parquetRoute({ page: "schema-field", fieldId: child.id }),
                })}
              >
                <span>{child.name}</span>
                <StorageTypeTag value={child.logicalType} layer="logical" />
              </DrillLink>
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
          <span aria-hidden="true"><WorkbenchIcon name="run" /></span>
          <p>{t("run.emptyMessage")}</p>
          <button type="button" onClick={() => onNavigate({ root: "query" })}>
            {t("run.openQuery")}
          </button>
        </div>
      </Panel>
    );
  }
  const artifacts = query.planEvidence.artifacts.length;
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
        {/* The Run's own readings carry the way in: a separate row of entry
          * cards restated the artifact and batch counts these metrics already
          * hold. Results has no metric here because the Run Result Tool owns
          * it, and the Outline still reaches every Run page. */}
        <OverviewMetricStrip
          metrics={[
            {
              id: "rows",
              icon: "results",
              tone: "data",
              label: t("run.rows"),
              value: formats.compact(query.totalRows),
              detail: t("run.rowsDetail", { count: formats.number(query.totalRows) }),
            },
            {
              id: "batches",
              icon: "arrow",
              tone: "data-file",
              label: t("run.batches"),
              value: formats.compact(query.totalBatches),
              detail: t("run.arrowSummary", {
                captured: formats.number(query.batches.length),
                total: formats.number(query.totalBatches),
              }),
              action: {
                label: t("run.openArrow", { count: formats.number(query.batches.length) }),
                onActivate: () => onNavigate({ root: "run", page: "arrow" }),
              },
            },
            {
              id: "artifacts",
              icon: "plan",
              tone: "manifest",
              label: t("run.artifacts"),
              value: formats.compact(artifacts),
              detail: t("run.planSummary", { count: formats.number(artifacts) }),
              action: {
                label: t("run.openPlans", { count: formats.number(artifacts) }),
                onActivate: () => onNavigate({ root: "run", page: "plans" }),
              },
            },
            {
              id: "query-scan-account",
              icon: "evidence",
              tone: "snapshot",
              label: t("nav.queryScanAccount"),
              value: t(queryScanAccountStateKey(query)),
              detail: queryScanAccountSummary(query, t),
              action: {
                label: t("run.openQueryScanAccount"),
                onActivate: () => onNavigate({ root: "run", page: "query-scan-account" }),
              },
            },
          ]}
        />
        <SqlHighlightedCode className="run-sql-evidence" value={query.sql} />
      </Panel>
    </div>
  );
}

function QueryScanAccountPanel({ query }: { query: QueryResult | null }) {
  const { formats, t } = useI18n();
  if (!query) {
    return (
      <Panel title={t("run.queryScanTitle")}>
        <div className="run-empty-state">
          <p>{t("run.queryScanNoRun")}</p>
        </div>
      </Panel>
    );
  }
  const availability = query.queryScanAccountAvailability;
  const accountLedger = (rows: readonly EvidenceRow[]) => (
    <StructureLedger
      label={t("run.queryScanLedger", { runId: query.runId })}
      groups={[{
        id: "query-scan-account",
        icon: "evidence",
        tone: "data",
        title: t("run.queryScanTitle"),
        subtitle: queryScanAccountSummary(query, t),
        rows,
      }]}
    />
  );
  if (availability.status === "noPaimonScan") {
    return (
      <Panel
        title={t("run.queryScanTitle")}
        subtitle={query.runId}
        actions={<Tag tone="neutral">{t("run.queryScanNoPaimonBadge")}</Tag>}
      >
        <p>{t("run.queryScanNoPaimon")}</p>
      </Panel>
    );
  }
  if (availability.status === "notImplemented") {
    return (
      <Panel
        title={t("run.queryScanTitle")}
        subtitle={query.runId}
        actions={<Tag tone="warning">{t("run.queryScanNotImplementedBadge")}</Tag>}
      >
        <div className="native-detail-page">
          <strong>{t("run.queryScanObserverUnavailable")}</strong>
          <p>{t("run.queryScanObserverDetail")}</p>
          {accountLedger([
            {
              term: t("run.queryScanDependencyRevision"),
              rank: "lead",
              value: { kind: "code", value: availability.dependencyRevision },
            },
          ])}
        </div>
      </Panel>
    );
  }
  if (availability.status === "notRetained") {
    const capacityUnit = t(availability.unit === "bytes"
      ? "run.queryScanUnitBytes"
      : "run.queryScanUnitItems");
    return (
      <Panel
        title={t("run.queryScanTitle")}
        subtitle={query.runId}
        actions={<Tag tone="warning">{t("run.queryScanNotRetainedBadge")}</Tag>}
      >
        <p>{t("run.queryScanNotRetained")}</p>
        {accountLedger([
          {
            term: t("run.queryScanPolicy"),
            value: { kind: "code", value: availability.policyVersion },
          },
          {
            term: t("run.queryScanPhase"),
            value: { kind: "code", value: availability.phase },
          },
          {
            term: t("run.queryScanAxis"),
            value: { kind: "code", value: availability.axis },
          },
          {
            // The refusal is about how the attempt stood against the declared
            // limit, so the attempt carries `of` and the limit is its own row:
            // the pair earns the mark instead of a composed "a / b" string, and
            // the unit rides on the terms because a count has no unit of its own.
            term: t("run.queryScanAttempted", { unit: capacityUnit }),
            rank: "lead",
            value: {
              kind: "count",
              value: availability.attempted,
              of: availability.limit,
            },
          },
          {
            term: t("run.queryScanLimit", { unit: capacityUnit }),
            value: {
              kind: "count",
              value: availability.limit,
              of: availability.limit,
            },
          },
        ])}
      </Panel>
    );
  }
  return (
    <Panel
      title={t("run.queryScanTitle")}
      subtitle={query.runId}
      actions={<Tag tone="positive">{t("run.queryScanAvailableBadge")}</Tag>}
    >
      <p>{t("run.queryScanAvailable")}</p>
      {accountLedger([
        {
          term: t("run.queryScanAccountSchema"),
          value: { kind: "count", value: availability.accountSchemaVersion },
        },
        {
          term: t("run.queryScanPolicy"),
          rank: "lead",
          value: { kind: "code", value: availability.policyVersion },
        },
        {
          term: t("run.queryScanClaimWindow"),
          value: {
            kind: "text",
            value: formats.duration(availability.claimDeadlineMillis),
          },
        },
      ])}
    </Panel>
  );
}

function queryScanAccountSummary(
  query: QueryResult,
  t: ReturnType<typeof useI18n>["t"],
): string {
  switch (query.queryScanAccountAvailability.status) {
    case "noPaimonScan": return t("run.queryScanNoPaimonSummary");
    case "notImplemented": return t("run.queryScanNotImplementedSummary");
    case "notRetained": return t("run.queryScanNotRetainedSummary");
    case "available": return t("run.queryScanAvailableSummary");
  }
}

/** The Account's state in the few words a metric can hold. */
function queryScanAccountStateKey(query: QueryResult): MessageKey {
  switch (query.queryScanAccountAvailability.status) {
    case "noPaimonScan": return "run.queryScanNoPaimonBadge";
    case "notImplemented": return "run.queryScanNotImplementedBadge";
    case "notRetained": return "run.queryScanNotRetainedBadge";
    case "available": return "run.queryScanAvailableBadge";
  }
}

/**
 * A level the route addresses while its bounded window is still arriving. The
 * title comes from the caller because the same wait happens under Paimon,
 * Parquet, and Run routes, and only the caller knows which one is waiting.
 */
function MissingRoute({ title, message }: { title: string; message: string }) {
  return (
    <WorkbenchLoadingState
      className="is-structure"
      title={title}
      message={message}
    />
  );
}

/**
 * A level the route addresses that the captured Revision does not contain.
 * Distinct from {@link MissingRoute}: nothing is on its way, so announcing a
 * wait would promise evidence that is never going to arrive.
 */
function AbsentRoute({
  icon,
  title,
  message,
}: {
  icon: WorkbenchIconName;
  title: string;
  message: string;
}) {
  return (
    <div className="page-detail-state" role="status">
      <WorkbenchIcon name={icon} />
      <strong>{title}</strong>
      <p>{message}</p>
    </div>
  );
}
