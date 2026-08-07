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
  InspectionSessionBinding,
  PaimonInspectorActions,
  PaimonInspectorData,
  PaimonManifestEntry,
  PaimonTableRoute,
  ParquetFileOverview,
  ParquetFileRoute,
  ParquetInspectorData,
  ParquetPreviewScope,
  QueryResult,
  RunTargetBinding,
  SchemaField,
} from "../../types";
import {
  addressedParquetPage,
  inspectionRouteKey,
  paimonRoute,
  parquetRoute,
  parquetRoutePage,
} from "../../workbench/inspectionRoute";
import { parquetPageCollectionKey } from "../../workbench/previewScope";
import { findSchemaTrace } from "../../workbench/schemaTrace";
import {
  ArrowPanel,
  ColumnChunkTable,
  OverviewPanel,
  QueryEditor,
  ResultTable,
  RowGroupTable,
  SchemaTree,
} from "../InspectorViews";
import { Panel } from "../Panel";
import { DefinitionRows } from "../primitives/DefinitionRows";
import { PlayGlyph } from "../primitives/PlayGlyph";
import { Tag } from "../primitives/Tag";
import { SqlHighlightedCode, sqlCompletionFields } from "../SqlEditor";
import { StorageTypeTag } from "../StorageSemantics";
import {
  ColumnChunkDetails,
  ParquetPageDetails,
  RowGroupDetails,
} from "../parquet/ParquetDetailInspector";
import {
  ParquetInlinePreview,
  ParquetPageTable,
} from "../parquet/ParquetPageViews";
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
  const heightMode = routeHeightMode(session.route, Boolean(session.data.preview));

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
  previewOpen = false,
): RouteHeightMode {
  if (previewOpen && route.root === "file") return "flow";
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
  if (route.root === "query") {
    return (
      <QueryEditor
        sessionId={sessionReference.sessionId}
        query={null}
        sql={ui.queryDraft}
        busy={ui.busy === "query" || queryBlocked}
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
    if (route.page === "plans") return <PlanPane query={data.query} height="fill" />;
    if (route.page === "results") return <ResultTable query={data.query} height="fill" />;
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
  const previewOpen = data.preview !== null;
  const tableHeight = previewOpen ? 320 : "fill";
  const previewScope = parquetPreviewScopeForRoute(page);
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
          routeContent = parquetPage
            ? (
                <div className="native-detail-page">
                  <ParquetPageDetails
                    page={parquetPage}
                    columnPath={column.path}
                    embedded
                  />
                </div>
              )
            : <MissingRoute message={t("route.readingPage")} />;
        }
      }
    }
  }

  // Every Parquet level has readable rows, so the scope is never absent here.
  if (!previewScope) return routeContent;
  return (
    <ParquetRoutePage
      sessionId={sessionReference.sessionId}
      scope={previewScope}
      preview={data.preview}
      ui={ui}
      actions={actions}
      showRowGroupColumn={page.page === "row-groups"}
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
  const { route, ui, tab: sessionReference } = session;
  if (route.root !== "file") return null;
  const page = route.file.kind === "paimonTable" ? route.file.page : null;
  const overview = data.overview;
  if (!page || !overview) return null;
  const previewOpen = data.preview !== null;
  const tableHeight = previewOpen ? 320 : "fill";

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
        preview: data.preview,
        query: data.query,
      }
    : null;
  const within = addressedParquetPage(route);
  // A data file the walk refused, or one whose format this slice cannot open,
  // has no readable rows, so it gets no preview control rather than one that
  // would always fail.
  // A data file the walk did not authorize has no readable rows; the Data file
  // panel already says why, so the page shows its structure without a control.
  const scope = entry.drillIn.status === "available"
    ? parquetPreviewScopeForRoute(within ?? { page: "overview" })
    : null;
  const content = dataFileRouteContent({
    entry,
    nested,
    within,
    data,
    ui,
    actions,
    tableHeight,
    tableScroll,
    rememberTableScroll,
    t,
  });
  if (!scope) return content;

  return (
    <ParquetRoutePage
      sessionId={sessionReference.sessionId}
      scope={scope}
      preview={data.preview}
      ui={ui}
      actions={actions}
      showRowGroupColumn={within?.page === "row-groups"}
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
  ui,
  actions,
  tableHeight,
  tableScroll,
  rememberTableScroll,
  t,
}: {
  entry: PaimonManifestEntry;
  nested: ParquetInspectorData | null;
  within: ParquetFileRoute | null;
  data: PaimonInspectorData;
  ui: InspectionSessionBinding["ui"];
  actions: PaimonInspectorActions;
  tableHeight: ViewportHeight;
  tableScroll: number;
  rememberTableScroll(value: number): void;
  t: ReturnType<typeof useI18n>["t"];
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
  if (within.page === "column-chunk" || within.page === "page") {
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
    return parquetPage
      ? (
          <div className="native-detail-page">
            <ParquetPageDetails
              page={parquetPage}
              columnPath={column.path}
              embedded
            />
          </div>
        )
      : <MissingRoute message={t("route.readingPage")} />;
  }
  return <PaimonDataFilePanel entry={entry} actions={actions} />;
}

function rowGroupOf(page: ParquetFileRoute): number {
  return page.page === "row-group"
    || page.page === "column-chunk"
    || page.page === "page"
    ? page.rowGroup
    : -1;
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
  const destinations = [
    {
      page: "snapshot" as const,
      glyph: "◷",
      label: t("paimon.snapshotTitle"),
      detail: overview.snapshotId === undefined
        ? t("paimon.noSnapshot")
        : `#${formats.number(overview.snapshotId)}`,
    },
    {
      page: "schema" as const,
      glyph: "⌘",
      label: t("paimon.schemaTitle"),
      detail: t("file.schemaSummary", {
        count: formats.number(overview.fields.length),
      }),
    },
    {
      page: "manifests" as const,
      glyph: "▤",
      label: t("paimon.manifestsTitle"),
      detail: formats.number(overview.manifestCount),
    },
  ];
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
        {destinations.map((item) => (
          <button
            type="button"
            key={item.page}
            onClick={() => onNavigate({
              root: "file",
              file: paimonRoute({ page: item.page }),
            })}
          >
            <span aria-hidden="true">{item.glyph}</span>
            <strong>{item.label}</strong>
            <small>{item.detail}</small>
            <i aria-hidden="true">›</i>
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
  sessionId,
  scope,
  preview,
  ui,
  actions,
  showRowGroupColumn,
  children,
}: {
  sessionId: string;
  scope: ParquetPreviewScope;
  preview: InspectionSessionBinding["data"]["preview"];
  ui: InspectionSessionBinding["ui"];
  actions: InspectionSessionBinding["actions"];
  showRowGroupColumn: boolean;
  children: ReactNode;
}) {
  const { t } = useI18n();
  const previewId = `parquet-inline-preview-${sessionId}`;
  const loading = ui.busy === "preview";
  return (
    <div className={`parquet-route-page ${preview ? "has-inline-preview" : ""}`}>
      <div className="parquet-route-page__toolbar">
        <div>
          <span className="eyebrow">{t("preview.routeKicker")}</span>
          <p>{t("preview.routeHelp")}</p>
        </div>
        <button
          type="button"
          className="parquet-preview-button"
          aria-controls={preview ? previewId : undefined}
          aria-expanded={Boolean(preview)}
          disabled={ui.busy !== null}
          onClick={() => void actions.loadPreview(scope, 0)}
        >
          {loading ? <span className="spinner" aria-hidden="true" /> : <PlayGlyph />}
          {loading ? t("preview.querying") : t("preview.queryCurrentData")}
        </button>
      </div>
      <div className="parquet-route-page__content">{children}</div>
      {preview && (
        <div id={previewId} className="parquet-route-page__preview">
          <ParquetInlinePreview
            state={preview}
            scope={scope}
            actions={actions}
            height={300}
            showRowGroupColumn={showRowGroupColumn}
          />
        </div>
      )}
    </div>
  );
}

function parquetPreviewScopeForRoute(
  route: ParquetFileRoute,
): ParquetPreviewScope | null {
  switch (route.page) {
    case "overview":
    case "schema":
    case "row-groups":
      return { kind: "file" };
    case "schema-field":
      return { kind: "schemaField", fieldPath: route.fieldId };
    case "row-group":
      return { kind: "rowGroup", rowGroup: route.rowGroup };
    case "column-chunk":
      return {
        kind: "columnChunk",
        rowGroup: route.rowGroup,
        column: route.column,
      };
    case "page":
      return {
        kind: "page",
        rowGroup: route.rowGroup,
        column: route.column,
        page: route.parquetPage,
      };
  }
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
          onClick={() => onNavigate({
            root: "file",
            file: parquetRoute({ page: "schema" }),
          })}
        >
          <span aria-hidden="true">⌘</span>
          <strong>{t("nav.schema")}</strong>
          <small>{t("file.schemaSummary", {
            count: formats.number(overview.leafColumnCount),
          })}</small>
          <i aria-hidden="true">›</i>
        </button>
        <button
          type="button"
          onClick={() => onNavigate({
            root: "file",
            file: parquetRoute({ page: "row-groups" }),
          })}
        >
          <span aria-hidden="true">▤</span>
          <strong>{t("nav.rowGroups")}</strong>
          <small>{t("file.rowGroupSummary", {
            count: formats.number(overview.rowGroupCount),
          })}</small>
          <i aria-hidden="true">›</i>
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
    page: "plans" | "results" | "arrow";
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
      page: "results",
      label: t("nav.results"),
      detail: t("run.resultSummary", {
        captured: query.rows.length,
        total: query.totalRows,
      }),
      glyph: "▦",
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
      <RunTargetBindingPanel binding={query.targetBinding} />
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

/**
 * What this Run read. A Run Tab outlives the navigation that produced it, so
 * the Revision has to be stated here rather than inferred from whatever Session
 * happens to be open beside it (ADR-0027).
 */
function RunTargetBindingPanel({ binding }: { binding: RunTargetBinding | null }) {
  const { formats, t } = useI18n();
  if (!binding) return null;
  const rows: Array<[string, ReactNode]> = [
    [t("run.bindingSource"), binding.sourceName],
    [t("run.bindingRevision"), <code key="revision">{binding.sourceRevision}</code>],
  ];
  if (binding.targetKind === "paimonTable") {
    rows.push(
      [t("run.bindingBranch"), binding.branch],
      [t("run.bindingSnapshot"), formats.number(binding.snapshotId)],
      [t("run.bindingSchema"), formats.number(binding.schemaId)],
    );
  }
  return (
    <Panel
      title={t("run.bindingTitle")}
      subtitle={t("run.bindingSubtitle")}
      surface="metadata"
    >
      <DefinitionRows rows={rows} />
    </Panel>
  );
}

function MissingRoute({ message }: { message: string }) {
  const { t } = useI18n();
  return (
    <Panel title={t("file.nativeStructure")}>
      <div className="route-loading">{message}</div>
    </Panel>
  );
}
