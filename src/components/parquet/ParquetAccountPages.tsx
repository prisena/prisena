import { useMemo, useState } from "react";
import { useI18n } from "../../i18n";
import { findSchemaTrace } from "../../workbench/schemaTrace";
import type {
  BoundedPage,
  ColumnChunk,
  InspectionPageDetailState,
  ParquetFileOverview,
  ParquetFileRoute,
  ParquetInspectorActions,
  ParquetInspectorData,
  ParquetPage,
  ParquetPageLayoutSection,
  RowGroup,
  SchemaField,
} from "../../types";
import { AccountCard, useAccountCardFocused } from "../primitives/AccountCard";
import {
  AccountBoundary,
  AccountGridPage,
  AccountSubjectBar,
} from "../primitives/AccountGridPage";
import type {
  AccountClaim,
  AccountCoverage,
} from "../primitives/accountEvidence";
import { DrillLink } from "../primitives/DrillLink";
import { Spinner } from "../primitives/Spinner";
import { AccountFacts } from "../primitives/StructureLedger";
import {
  CompressionRatioIndicator,
  SortingDirectionLabel,
} from "../primitives/StorageEvidenceSemantics";
import {
  StorageCodecTag,
  StorageEncodingTag,
  StorageTypePair,
  StorageTypeTag,
} from "../primitives/StorageSemantics";
import type { EvidenceRow } from "../primitives/structureEvidence";
import { Tag } from "../primitives/Tag";
import { TargetHeader } from "../primitives/TargetHeader";
import {
  AccountCollection,
  accountRowHeight,
  pageCoverage,
  pageHasRows,
  GRID_CELL_ROWS,
} from "../table/AccountCollection";
import { evidenceColumns } from "../table/columns";
import {
  VirtualTable,
  type ViewportHeight,
  type VirtualColumn,
} from "../table/VirtualTable";
import { ByteSampleView } from "./ByteSampleView";
import {
  columnChunkIdentityRows,
  columnChunkIndexRows,
  columnChunkLayoutRows,
  columnChunkStatisticRows,
  matchingParquetPageDetailState,
  pagePayloadLayoutColumns,
  pageHeaderRows,
  pageStoredBytesTriggerId,
  PagePayloadHexEvidence,
  parquetPageDetailIdentity,
  parquetPageIdentityRows,
  parquetPageKindLabel,
  parquetPageLayoutRows,
  parquetPageRowRows,
  parquetPageStorageRows,
  rowGroupIndexCoverageRows,
  rowGroupLayoutRows,
  rowGroupStructureRows,
  storedByteSample,
} from "./ParquetDetailInspector";
import { ParquetPageKindBadge } from "./ParquetPageKindBadge";
import { PageRowRange } from "./ParquetPageViews";
import {
  CoverageBar,
  parquetFormatRows,
  parquetIndexRows,
  parquetRevisionBindingRow,
  parquetSourceAccessRows,
  parquetStoredBytesRows,
} from "./ParquetStructureViews";
import { compressionRatio } from "./parquetModel";

/**
 * Parquet under the Account Grid (ADR-0075).
 *
 * Parquet is the reference containment chain — file, Row Group, Column Chunk,
 * physical Page, plus the schema tree and one stored-payload leaf — and it was
 * the one format whose page composition lived inside `SessionRoute` rather than
 * in a module of its own, which is precisely why its containers drifted from
 * every other format's. This module is that missing seam: the Workbench hands
 * over data, the addressed level, and where each drill leads, and every route
 * answers with exactly one Account Grid page.
 *
 * Two Parquet-specific readings shape the cards. A Column Chunk's
 * `columnIndex`/`offsetIndex`/`bloomFilter` triple is availability, not health:
 * `NotPresent` means the writer wrote no such structure, so it reads as an
 * absent value and never as a warning. And Page Detail is admitted by one
 * Introspect call that fills four accounts at once, so the control stays
 * page-scoped and each gated card states `onDemand` instead of repeating it.
 */

type ParquetStructureActions = Pick<
  ParquetInspectorActions,
  | "loadRowGroupPage"
  | "selectRowGroup"
  | "loadColumnChunkPage"
  | "selectColumn"
  | "loadParquetPagePage"
  | "selectParquetPage"
>;

type Translate = ReturnType<typeof useI18n>["t"];

export function ParquetStructureView({
  data,
  route,
  actions,
  ownerKey,
  subjectKey,
  scrollTop,
  onScrollTopChange,
  onOpenSchema,
  onOpenRowGroups,
  onOpenSchemaField,
  onOpenStoredPayload,
  onBackToPage,
}: {
  data: ParquetInspectorData;
  route: ParquetFileRoute;
  actions: ParquetStructureActions;
  /** Keeps two Tabs on the same Page from sharing a return-focus target. */
  ownerKey: string;
  /** Keeps two data files at the same coordinates from sharing Page Detail. */
  subjectKey: string;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  onOpenSchema?(): void;
  onOpenRowGroups?(): void;
  onOpenSchemaField?(fieldId: string): void;
  onOpenStoredPayload?(): void;
  onBackToPage?(): void;
}) {
  if (route.page === "overview") {
    return data.overview
      ? (
          <ParquetOverviewPage
            overview={data.overview}
            onOpenSchema={onOpenSchema}
            onOpenRowGroups={onOpenRowGroups}
          />
        )
      : null;
  }
  if (route.page === "schema") {
    return data.overview
      ? (
          <ParquetSchemaPage
            schema={data.overview.schema}
            onOpenField={onOpenSchemaField}
            scrollTop={scrollTop}
            onScrollTopChange={onScrollTopChange}
          />
        )
      : null;
  }
  if (route.page === "schema-field") {
    return data.overview
      ? (
          <ParquetSchemaFieldPage
            schema={data.overview.schema}
            fieldId={route.fieldId}
            onOpenField={onOpenSchemaField}
          />
        )
      : null;
  }
  if (route.page === "row-groups") {
    return (
      <ParquetRowGroupsPage
        page={rowGroupWindow(data)}
        declared={data.overview?.rowGroupCount}
        onSelect={actions.selectRowGroup}
        onPageChange={actions.loadRowGroupPage}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
    );
  }

  const group = data.rowGroups.find((item) => item.ordinal === route.rowGroup);
  if (route.page === "row-group") {
    return (
      <ParquetRowGroupPage
        ordinal={route.rowGroup}
        group={group}
        columns={data.columnChunks[route.rowGroup] ?? null}
        onSelect={actions.selectColumn}
        onPageChange={(offset) => actions.loadColumnChunkPage(route.rowGroup, offset)}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
    );
  }

  const chunk = data.columnChunks[route.rowGroup]?.items.find(
    (item) => item.ordinal === route.column,
  );
  const pages = data.pages[`${route.rowGroup}:${route.column}`] ?? null;
  if (route.page === "column-chunk") {
    return (
      <ParquetColumnChunkPage
        rowGroup={route.rowGroup}
        column={route.column}
        chunk={chunk}
        pages={pages}
        onSelect={actions.selectParquetPage}
        onPageChange={(offset) => actions.loadParquetPagePage(
          route.rowGroup,
          route.column,
          offset,
        )}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
    );
  }

  const parquetPage = pages?.items.find((item) => item.ordinal === route.parquetPage);
  if (route.page === "page-stored-payload") {
    return (
      <ParquetStoredPayloadPage
        ordinal={route.parquetPage}
        rowGroup={route.rowGroup}
        column={route.column}
        page={parquetPage}
        ownerKey={ownerKey}
        subjectKey={subjectKey}
        detailState={data.pageDetail}
        onBack={onBackToPage}
      />
    );
  }

  return (
    <ParquetPagePage
      ordinal={route.parquetPage}
      rowGroup={route.rowGroup}
      column={route.column}
      page={parquetPage}
      columnPath={chunk?.path}
      ownerKey={ownerKey}
      subjectKey={subjectKey}
      detailState={data.pageDetail}
      onOpenStoredPayload={onOpenStoredPayload}
    />
  );
}

function ParquetOverviewPage({
  overview,
  onOpenSchema,
  onOpenRowGroups,
}: {
  overview: ParquetFileOverview;
  onOpenSchema?(): void;
  onOpenRowGroups?(): void;
}) {
  const { formats, t } = useI18n();
  const format = parquetFormatRows(overview, t);
  const indexes = parquetIndexRows(overview, t);
  const storage: EvidenceRow[] = [
    ...parquetStoredBytesRows(overview, t, formats),
    { term: t("overview.fileSize"), value: { kind: "bytes", value: overview.fileSize } },
    parquetRevisionBindingRow(t),
  ];
  const access = parquetSourceAccessRows(overview, t);
  const remoteAccess = overview.sourceAccess?.kind === "remote"
    ? overview.sourceAccess
    : null;

  const claims: AccountClaim[] = [
    {
      id: "rows",
      icon: "results",
      tone: "data",
      label: t("overview.rows"),
      value: formats.compact(overview.rowCount),
      of: t("overview.rowsDetail", { count: formats.number(overview.rowCount) }),
    },
    {
      id: "row-groups",
      icon: "rowGroup",
      tone: "row-group",
      label: t("overview.rowGroups"),
      value: formats.number(overview.rowGroupCount),
      of: t("overview.footerMetadata"),
      action: onOpenRowGroups && {
        label: t("overview.openRowGroups", {
          count: formats.number(overview.rowGroupCount),
        }),
        onActivate: onOpenRowGroups,
      },
    },
    {
      id: "leaf-columns",
      icon: "schema",
      tone: "schema",
      label: t("overview.leafColumns"),
      value: formats.number(overview.leafColumnCount),
      of: t("overview.physicalLeaves"),
      action: onOpenSchema && {
        label: t("overview.openSchema", {
          count: formats.number(overview.leafColumnCount),
        }),
        onActivate: onOpenSchema,
      },
    },
    // The one Parquet headline that genuinely is a share: stored bytes are a
    // part of the bytes the writer encoded, and the ratio is that relation.
    {
      id: "compressed",
      icon: "parquet",
      tone: "file",
      label: t("overview.compressed"),
      value: formats.bytes(overview.compressedBytes),
      of: t("overview.compressedOf", {
        total: formats.bytes(overview.uncompressedBytes),
        ratio: formats.ratio(overview.uncompressedBytes, overview.compressedBytes),
      }),
    },
  ];

  return (
    <AccountGridPage
      pageKey="parquet:overview"
      className="parquet-overview-page"
      identity={<TargetHeader overview={overview} />}
      claims={claims}
      boundary={(
        <AccountBoundary
          scope={t("account.scopeOpenAttempt")}
          // The cleartext-HTTP tag on the identity band says the transport was
          // allowed; the caveat itself belongs with what the read could not
          // settle, beside every other notice the Open Attempt reported.
          warnings={[
            ...(remoteAccess?.httpWarning ? [t("overview.httpWarningDetail")] : []),
            ...overview.warnings,
          ]}
        />
      )}
    >
      <AccountCard
        id="parquet-format"
        icon="parquet"
        tone="file"
        title={t("overview.format")}
        question={t("overview.observedFromFooter")}
        coverage={{ kind: "complete", retained: format.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("overview.format")} rows={format} />
      </AccountCard>

      <AccountCard
        id="parquet-indexes"
        icon="columnChunk"
        tone="column"
        title={t("overview.encodingIndexes")}
        question={t("overview.availabilityNotLoadState")}
        coverage={{ kind: "complete", retained: indexes.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("overview.encodingIndexes")} rows={indexes} />
      </AccountCard>

      <AccountCard
        id="parquet-storage"
        icon="dataFile"
        tone="data"
        title={t("overview.storage")}
        question={t("overview.distinctByteSemantics")}
        coverage={{ kind: "complete", retained: storage.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("overview.storage")} rows={storage} />
      </AccountCard>

      {/* Where the bytes came from is a reading of the Open Attempt rather than
        * of the footer, so it is its own account with its own origin: a guarded
        * remote read observed request and byte counts no decoder declared. */}
      <AccountCard
        id="parquet-source-access"
        icon="evidence"
        tone="file"
        title={t("overview.sourceAccess")}
        coverage={{ kind: "complete", retained: access.length }}
        provenance={overview.remoteReadSummary ? "observedRead" : "decoderNative"}
      >
        <AccountFacts label={t("overview.sourceAccess")} rows={access} />
      </AccountCard>
    </AccountGridPage>
  );
}

function ParquetSchemaPage({
  schema,
  onOpenField,
  scrollTop,
  onScrollTopChange,
}: {
  schema: SchemaField[];
  onOpenField?(fieldId: string): void;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { formats, t } = useI18n();
  const [expanded, setExpanded] = useState<Set<string>>(() =>
    new Set(schema.filter((field) => field.children?.length).map((field) => field.id)),
  );
  const rows = useMemo(() => flattenSchema(schema, expanded), [schema, expanded]);
  const declared = useMemo(() => countSchemaNodes(schema), [schema]);

  return (
    <AccountGridPage
      pageKey="parquet:schema"
      className="parquet-schema-page"
      identity={(
        <AccountSubjectBar
          icon="schema"
          tone="schema"
          kind={t("schema.kind")}
          name={t("schema.title")}
          address={t("schema.declaredNodes", { count: formats.number(declared) })}
        />
      )}
    >
      {/* A collapsed subtree is evidence the reader put away, not evidence the
        * account lost: the tree keeps every node it was given, and the header
        * states how many of them the current disclosure shows. */}
      <AccountCard
        id="parquet-schema"
        wide
        icon="schema"
        tone="schema"
        title={t("schema.title")}
        question={t("schema.subtitle", { count: formats.number(rows.length) })}
        coverage={{ kind: "complete", retained: rows.length, of: declared }}
        provenance="decoderNative"
      >
        <SchemaFieldTree
          rows={rows}
          expanded={expanded}
          onToggleField={(fieldId) => setExpanded((current) => {
            const next = new Set(current);
            if (next.has(fieldId)) next.delete(fieldId);
            else next.add(fieldId);
            return next;
          })}
          onOpenField={onOpenField}
          scrollTop={scrollTop}
          onScrollTopChange={onScrollTopChange}
        />
      </AccountCard>
    </AccountGridPage>
  );
}

function ParquetSchemaFieldPage({
  schema,
  fieldId,
  onOpenField,
}: {
  schema: SchemaField[];
  fieldId: string;
  onOpenField?(fieldId: string): void;
}) {
  const { formats, t } = useI18n();
  const trace = findSchemaTrace(schema, fieldId);
  if (!trace) {
    return (
      <AccountGridPage
        pageKey={`parquet:schema-field:${fieldId}`}
        className="parquet-schema-field-page"
        identity={(
          <AccountSubjectBar
            icon="schema"
            tone="schema"
            kind={t("schema.fieldKind")}
            name={fieldId}
          />
        )}
      >
        {/* The Route addresses a field the captured Revision's footer never
          * declared. Nothing is on its way, so the account states the reason
          * and renders no body rather than leaving the page blank. */}
        <AccountCard
          id="parquet-schema-field"
          wide
          icon="schema"
          tone="schema"
          title={t("route.fieldMissingTitle")}
          question={t("route.fieldMissing")}
          coverage={{ kind: "unavailable", reason: t("schema.fieldNotInRevision") }}
          provenance="decoderNative"
        />
      </AccountGridPage>
    );
  }

  const field = trace[trace.length - 1];
  const path = trace.map((item) => item.name).join(".");
  const children = field.children ?? [];
  const identity = schemaFieldRows(field, path, t);

  return (
    <AccountGridPage
      pageKey={`parquet:schema-field:${fieldId}`}
      className="parquet-schema-field-page"
      identity={(
        <AccountSubjectBar
          icon="schema"
          tone="schema"
          kind={t("schema.fieldKind")}
          name={field.name}
          address={path}
        />
      )}
    >
      <AccountCard
        id="parquet-schema-field"
        icon="schema"
        tone="schema"
        title={field.name}
        question={t("file.schemaFieldNative")}
        coverage={{ kind: "complete", retained: identity.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("schema.fieldLedger", { path })} rows={identity} />
      </AccountCard>

      <AccountCard
        id="parquet-schema-children"
        icon="schema"
        tone="schema"
        title={t("file.childFields")}
        question={children.length
          ? t("file.childFieldsSummary", { count: formats.number(children.length) })
          : undefined}
        // A leaf has no children to omit: the schema declares none, which is
        // what the field IS rather than something a bound kept back.
        coverage={children.length
          ? { kind: "complete", retained: children.length }
          : { kind: "notApplicable", reason: t("schema.leafField") }}
        provenance="decoderNative"
      >
        {children.length
          ? (
              <div className="child-field-list">
                {children.map((child) => (
                  <DrillLink
                    key={child.id}
                    aria-label={t("schema.openField", { path: `${path}.${child.name}` })}
                    onClick={() => onOpenField?.(child.id)}
                  >
                    <span>{child.name}</span>
                    <StorageTypeTag value={child.logicalType} layer="logical" />
                  </DrillLink>
                ))}
              </div>
            )
          : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

function ParquetRowGroupsPage({
  page,
  declared,
  onSelect,
  onPageChange,
  scrollTop,
  onScrollTopChange,
}: {
  page: BoundedPage<RowGroup> | null;
  /** What the footer declared, which decides what an empty window means. */
  declared?: number;
  onSelect(ordinal: number): void | Promise<void>;
  onPageChange(offset: number): void | Promise<void>;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { formats, t } = useI18n();
  const measured = evidenceColumns(formats);
  const columns: VirtualColumn<RowGroup>[] = [
    { key: "ordinal", label: t("rowGroups.ordinal"), width: 92, minWidth: 78, maxWidth: 140, tone: "row-group", sortValue: (row) => row.ordinal, render: (row) => <DrillLink aria-label={t("rowGroups.open", { rowGroup: row.ordinal })} onClick={() => void onSelect(row.ordinal)}><code>#{row.ordinal}</code></DrillLink> },
    measured.number({ key: "rows", label: t("rowGroups.rows"), width: 116, minWidth: 88, maxWidth: 180, value: (row) => row.rows }),
    measured.bytes({ key: "compressed", label: t("rowGroups.compressed"), width: 112, minWidth: 92, maxWidth: 180, value: (row) => row.compressedBytes }),
    measured.bytes({ key: "uncompressed", label: t("rowGroups.uncompressed"), width: 120, minWidth: 96, maxWidth: 190, value: (row) => row.uncompressedBytes }),
    { key: "ratio", label: t("rowGroups.ratio"), width: 80, minWidth: 68, maxWidth: 130, align: "end", sortValue: (row) => compressionRatio(row.uncompressedBytes, row.compressedBytes), render: (row) => <CompressionRatioIndicator ratio={compressionRatio(row.uncompressedBytes, row.compressedBytes)} value={formats.ratio(row.uncompressedBytes, row.compressedBytes)} /> },
    measured.bytes({ key: "offset", label: t("rowGroups.fileOffset"), width: 128, minWidth: 96, maxWidth: 190, value: (row) => row.offset }),
    { key: "index", label: t("rowGroups.pageIndexes"), width: 116, minWidth: 96, maxWidth: 190, sortValue: (row) => row.indexCoverage, render: (row) => <CoverageBar value={row.indexCoverage} /> },
    { key: "bloom", label: t("rowGroups.bloom"), width: 104, minWidth: 88, maxWidth: 180, sortValue: (row) => row.bloomCoverage, render: (row) => row.bloomCoverage ? <CoverageBar value={row.bloomCoverage} /> : <span className="muted">{t("overview.notPresent")}</span> },
    { key: "sort", label: t("rowGroups.sorting"), width: 160, minWidth: 120, maxWidth: 320, grow: 1, sortValue: (row) => row.sortKey, render: (row) => row.sortKey ? <SortingDirectionLabel value={row.sortKey} /> : "—" },
  ];

  return (
    <AccountGridPage
      pageKey="parquet:row-groups"
      className="parquet-row-groups-page"
      identity={(
        <AccountSubjectBar
          icon="rowGroup"
          tone="row-group"
          kind={t("overview.rowGroups")}
          name={t("rowGroups.title")}
          address={t("overview.footerMetadata")}
        />
      )}
    >
      <AccountCard
        id="parquet-row-groups"
        wide
        icon="rowGroup"
        tone="row-group"
        title={t("rowGroups.title")}
        question={page
          ? t("file.rowGroupSummary", { count: formats.number(page.total) })
          : undefined}
        coverage={pageCoverage(page, declared === 0
          ? { kind: "notApplicable", reason: t("rowGroups.noneDeclared") }
          : { kind: "notRetained", reason: t("rowGroups.windowNotRetained") })}
        provenance="decoderNative"
      >
        {/* The ordinal is the only way in, so the table keeps `table`
          * semantics rather than claiming a selectable grid the reader cannot
          * activate from anywhere but that one link. */}
        {pageHasRows(page) ? (
          <AccountCollection
            ariaLabel={t("rowGroups.ariaLabel")}
            page={page}
            columns={columns}
            rowKey={(row) => row.ordinal}
            emptyLabel={t("rowGroups.empty")}
            previousLabel={t("rowGroups.previousPage")}
            nextLabel={t("rowGroups.nextPage")}
            onPageChange={onPageChange}
            scrollTop={scrollTop}
            onScrollTopChange={onScrollTopChange}
          />
        ) : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

function ParquetRowGroupPage({
  ordinal,
  group,
  columns,
  onSelect,
  onPageChange,
  scrollTop,
  onScrollTopChange,
}: {
  ordinal: number;
  group?: RowGroup;
  columns: BoundedPage<ColumnChunk> | null;
  onSelect(chunk: ColumnChunk): void;
  onPageChange(offset: number): void | Promise<void>;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { formats, t } = useI18n();
  const identity = (
    <AccountSubjectBar
      icon="rowGroup"
      tone="row-group"
      kind={t("rowGroups.kind")}
      name={t("inspector.rowGroup", { rowGroup: ordinal })}
      address={group
        ? t("rowGroups.address", {
            ordinal: formats.number(group.ordinal),
            offset: formats.bytes(group.offset),
          })
        : undefined}
    />
  );

  if (!group) {
    return (
      <AccountGridPage
        pageKey={`parquet:row-group:${ordinal}`}
        className="parquet-row-group-page"
        identity={identity}
      >
        {/* Route hydration, not an open-time reading: the addressed Row Group
          * is on its way in the next bounded window. */}
        <AccountCard
          id="parquet-row-group-structure"
          wide
          icon="rowGroup"
          tone="row-group"
          title={t("inspector.structure")}
          question={t("route.readingRowGroup")}
          coverage={{ kind: "pending" }}
          provenance="decoderNative"
        />
      </AccountGridPage>
    );
  }

  const structure = rowGroupStructureRows(group, t);
  const layout = rowGroupLayoutRows(group, t, formats);
  const coverageRows = rowGroupIndexCoverageRows(group, t);

  return (
    <AccountGridPage
      pageKey={`parquet:row-group:${ordinal}`}
      className="parquet-row-group-page"
      identity={identity}
    >
      <AccountCard
        id="parquet-row-group-structure"
        icon="rowGroup"
        tone="row-group"
        title={t("inspector.structure")}
        question={t("inspector.nativeRowGroup")}
        coverage={{ kind: "complete", retained: structure.length }}
        provenance="decoderNative"
      >
        <AccountFacts
          label={t("inspector.rowGroupLedgerLabel", { rowGroup: group.ordinal })}
          rows={structure}
        />
      </AccountCard>

      <AccountCard
        id="parquet-row-group-layout"
        icon="dataFile"
        tone="file"
        title={t("inspector.physicalLayout")}
        question={t("overview.distinctByteSemantics")}
        coverage={{ kind: "complete", retained: layout.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("inspector.physicalLayout")} rows={layout} />
      </AccountCard>

      <AccountCard
        id="parquet-row-group-indexes"
        icon="schema"
        tone="schema"
        title={t("inspector.auxiliaryStructures")}
        question={t("inspector.rowGroupCoverage")}
        coverage={{ kind: "complete", retained: coverageRows.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("inspector.auxiliaryStructures")} rows={coverageRows} />
      </AccountCard>

      {/* Column Chunks are a bounded sequence, so they read as a table beside
        * every other level's table. A card grid inside a card would be a second
        * grammar for the same containment step. */}
      <AccountCard
        id="parquet-row-group-columns"
        icon="columnChunk"
        tone="column"
        title={t("columns.title")}
        question={columns
          ? t("columns.subtitle", {
              rowGroup: ordinal,
              count: formats.number(columns.total),
            })
          : undefined}
        coverage={pageCoverage(columns, {
          kind: "notRetained",
          reason: t("columns.windowNotRetained"),
        })}
        provenance="decoderNative"
      >
        {pageHasRows(columns) ? (
          <ParquetColumnChunkCollection
            page={columns}
            rowGroup={ordinal}
            onSelect={onSelect}
            onPageChange={onPageChange}
            scrollTop={scrollTop}
            onScrollTopChange={onScrollTopChange}
          />
        ) : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

function ParquetColumnChunkPage({
  rowGroup,
  column,
  chunk,
  pages,
  onSelect,
  onPageChange,
  scrollTop,
  onScrollTopChange,
}: {
  rowGroup: number;
  column: number;
  chunk?: ColumnChunk;
  pages: BoundedPage<ParquetPage> & { warnings: string[] } | null;
  onSelect(page: ParquetPage): void;
  onPageChange(offset: number): void | Promise<void>;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { formats, t } = useI18n();
  const identity = (
    <AccountSubjectBar
      icon="columnChunk"
      tone="column"
      kind={t("columns.kind")}
      name={chunk?.path ?? t("pages.columnOrdinal", { column })}
      address={t("inspector.rowGroupColumnKicker", { rowGroup, column })}
    />
  );

  if (!chunk) {
    return (
      <AccountGridPage
        pageKey={`parquet:column-chunk:${rowGroup}:${column}`}
        className="parquet-column-chunk-page"
        identity={identity}
      >
        <AccountCard
          id="parquet-column-chunk-identity"
          wide
          icon="columnChunk"
          tone="column"
          title={t("inspector.identityEncoding")}
          question={t("route.readingColumnChunk")}
          coverage={{ kind: "pending" }}
          provenance="decoderNative"
        />
      </AccountGridPage>
    );
  }

  const identityRows = columnChunkIdentityRows(chunk, t);
  // Statistics and index availability are both footer readings about this one
  // Chunk, and the card title says so rather than filing an availability under
  // a heading that promises statistics.
  const statistics = [
    ...columnChunkStatisticRows(chunk, t),
    ...columnChunkIndexRows(chunk, t),
  ];
  const layout = columnChunkLayoutRows(chunk, t, formats);

  return (
    <AccountGridPage
      pageKey={`parquet:column-chunk:${rowGroup}:${column}`}
      className="parquet-column-chunk-page"
      identity={identity}
      boundary={(
        <AccountBoundary
          scope={t("pages.scopePageMetadataRead")}
          warnings={pages?.warnings ?? []}
        />
      )}
    >
      <AccountCard
        id="parquet-column-chunk-identity"
        icon="columnChunk"
        tone="column"
        title={t("inspector.identityEncoding")}
        question={t("inspector.nativeColumnChunk")}
        coverage={{ kind: "complete", retained: identityRows.length }}
        provenance="decoderNative"
      >
        <AccountFacts
          label={t("inspector.columnChunkLedgerLabel", { path: chunk.path })}
          rows={identityRows}
        />
      </AccountCard>

      <AccountCard
        id="parquet-column-chunk-statistics"
        icon="results"
        tone="data"
        title={t("columns.statisticsIndexes")}
        question={t("inspector.footerStatistics")}
        coverage={{ kind: "complete", retained: statistics.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("columns.statisticsIndexes")} rows={statistics} />
      </AccountCard>

      <AccountCard
        id="parquet-column-chunk-layout"
        icon="dataFile"
        tone="file"
        title={t("inspector.physicalLayout")}
        question={t("overview.distinctByteSemantics")}
        coverage={{ kind: "complete", retained: layout.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("inspector.physicalLayout")} rows={layout} />
      </AccountCard>

      <AccountCard
        id="parquet-column-chunk-pages"
        icon="page"
        tone="page"
        title={t("pages.title")}
        question={t("pages.physicalOrdinalNote")}
        coverage={pageCoverage(pages, {
          kind: "notRetained",
          reason: t("pages.windowNotRetained"),
        })}
        provenance="decoderNative"
      >
        {pageHasRows(pages) ? (
          <ParquetPageCollection
            page={pages}
            rowGroup={rowGroup}
            column={column}
            onSelect={onSelect}
            onPageChange={onPageChange}
            scrollTop={scrollTop}
            onScrollTopChange={onScrollTopChange}
          />
        ) : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

function ParquetPagePage({
  ordinal,
  rowGroup,
  column,
  page,
  columnPath,
  ownerKey,
  subjectKey,
  detailState,
  onOpenStoredPayload,
}: {
  ordinal: number;
  rowGroup: number;
  column: number;
  page?: ParquetPage;
  columnPath?: string;
  ownerKey: string;
  subjectKey: string;
  detailState: InspectionPageDetailState | null;
  onOpenStoredPayload?(): void;
}) {
  const { formats, t } = useI18n();
  if (!page) {
    return (
      <AccountGridPage
        pageKey={`parquet:page:${rowGroup}:${column}:${ordinal}`}
        className="parquet-page-page"
        identity={(
          <AccountSubjectBar
            icon="page"
            tone="page"
            kind={t("pages.physicalPage")}
            name={t("pages.pageLabel", { ordinal })}
          />
        )}
      >
        <AccountCard
          id="parquet-page-identity"
          wide
          icon="page"
          tone="page"
          title={t("pages.identity")}
          question={t("route.readingPage")}
          coverage={{ kind: "pending" }}
          provenance="decoderNative"
        />
      </AccountGridPage>
    );
  }

  const pageIdentity = parquetPageDetailIdentity(ownerKey, subjectKey, page);
  const state = matchingParquetPageDetailState(detailState, page, subjectKey);
  const detail = state?.data ?? null;
  const busy = Boolean(state?.loading);
  const failure = state?.error ?? null;
  /**
   * What a Detail-backed account says before it has been admitted. Introspect
   * is a Live operation, so `pending` is honest here in a way it never is for
   * open-time evidence, and only a failed read warns.
   */
  const unadmitted = (): AccountCoverage => {
    if (busy) return { kind: "pending" };
    if (failure) return { kind: "unavailable", reason: t("pages.detailFailed") };
    return { kind: "onDemand", reason: t("pages.introspectToAdmit") };
  };

  const identityRows = parquetPageIdentityRows(page, columnPath, t);
  const layoutRows = parquetPageLayoutRows(page, t, formats);
  const rowRows = parquetPageRowRows(page, t, formats);
  const sections: BoundedPage<ParquetPageLayoutSection> | null = detail
    ? {
        offset: 0,
        limit: detail.layout.sections.length,
        total: detail.layout.sections.length,
        items: detail.layout.sections,
      }
    : null;

  return (
    <AccountGridPage
      pageKey={`parquet:page:${rowGroup}:${column}:${ordinal}`}
      className="parquet-page-page"
      identity={(
        <AccountSubjectBar
          icon="page"
          tone="page"
          kind={parquetPageKindLabel(page.kind, t)}
          name={t("pages.pageLabel", { ordinal: page.ordinal })}
          address={t("pages.pageAddress", {
            rowGroup,
            column,
            offset: formats.bytes(page.offset),
          })}
          tags={<ParquetPageKindBadge kind={page.kind} />}
        />
      )}
      // One Introspect fills four accounts at once, so its progress and its
      // failure are page-scoped announcements rather than four repeated ones.
      actions={busy
        ? (
            <span className="loading-label" role="status">
              <Spinner /> {t("introspect.loadingMessage")}
            </span>
          )
        : failure
          ? (
              <span className="loading-label" role="alert">
                <Tag tone="warning">{t("pages.detailFailed")}</Tag>
              </span>
            )
          : undefined}
      boundary={(
        <AccountBoundary
          scope={t("pages.scopePageIntrospect")}
          warnings={[
            ...(failure ? [failure] : []),
            ...(detail?.warnings ?? []),
          ]}
        />
      )}
    >
      <AccountCard
        id="parquet-page-identity"
        icon="page"
        tone="page"
        title={t("pages.identity")}
        question={t("pages.physicalOrdinalNote")}
        coverage={{ kind: "complete", retained: identityRows.length }}
        provenance="decoderNative"
      >
        <AccountFacts
          label={t("pages.pageLedgerLabel", { ordinal: page.ordinal })}
          rows={identityRows}
        />
      </AccountCard>

      <AccountCard
        id="parquet-page-layout"
        icon="dataFile"
        tone="file"
        title={t("pages.physicalLayout")}
        question={t("pages.pageHeaderEvidence")}
        coverage={{ kind: "complete", retained: layoutRows.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("pages.physicalLayout")} rows={layoutRows} />
      </AccountCard>

      <AccountCard
        id="parquet-page-rows"
        icon="results"
        tone="data"
        title={t("pages.rowEvidence")}
        question={t("pages.rowEvidenceNote")}
        coverage={{ kind: "complete", retained: rowRows.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("pages.rowEvidence")} rows={rowRows} />
      </AccountCard>

      {/* Preview is the only home of logical rows, so this account states
        * whether this Page can yield them and never shows one. */}
      <AccountCard
        id="parquet-page-preview"
        icon="preview"
        tone="data"
        title={t("pages.inlinePreview")}
        question={t("preview.pageEvidenceSubtitle")}
        coverage={page.previewAvailable
          ? { kind: "onDemand", reason: t("pages.previewOnDemand") }
          : {
              kind: "notApplicable",
              reason: page.previewUnavailableReason ?? t("pages.previewUnavailable"),
            }}
        provenance="decoderNative"
      />

      <AccountCard
        id="parquet-page-header"
        icon="pageData"
        tone="page"
        title={t("pages.detailHeader")}
        question={t("pages.detailHeaderNote")}
        coverage={detail
          ? { kind: "complete", retained: pageHeaderRows(detail, formats, t).length }
          : unadmitted()}
        provenance="decoderNative"
      >
        {detail
          ? (
              <AccountFacts
                label={t("pages.detailLedgerLabel", { ordinal: detail.page })}
                rows={pageHeaderRows(detail, formats, t)}
              />
            )
          : undefined}
      </AccountCard>

      <AccountCard
        id="parquet-page-storage"
        icon="dataFile"
        tone="file"
        title={t("pages.detailStorage")}
        question={t("pages.detailStorageNote")}
        coverage={detail
          ? {
              kind: "sample",
              sampledBytes: detail.storage.sampledBytes,
              totalBytes: detail.header.compressedBytes,
              truncated: detail.storage.sampleTruncated,
            }
          : unadmitted()}
        provenance="decoderNative"
      >
        {detail
          ? (
              <AccountFacts
                label={t("pages.detailStorage")}
                rows={parquetPageStorageRows(detail, t, formats)}
              />
            )
          : undefined}
      </AccountCard>

      {/* The stored bytes as written, and the one control that opens them full
        * width. The trigger keeps its id so the child route can return focus
        * to exactly the control the reader left from. */}
      <AccountCard
        id="parquet-page-on-disk"
        wide
        icon="pageData"
        tone="data"
        title={t("pages.detailOnDiskPayload")}
        question={t("pages.detailOnDiskPayloadNote")}
        coverage={detail
          ? {
              kind: "sample",
              sampledBytes: detail.storage.sampledBytes,
              totalBytes: detail.header.compressedBytes,
              truncated: detail.storage.sampleTruncated,
            }
          : unadmitted()}
        provenance="sourceArtifact"
      >
        {detail && onOpenStoredPayload
          ? (
              <PagePayloadHexEvidence
                detail={detail}
                inspectButtonId={pageStoredBytesTriggerId(pageIdentity)}
                onInspect={onOpenStoredPayload}
              />
            )
          : undefined}
      </AccountCard>

      <AccountCard
        id="parquet-page-payload-layout"
        wide
        icon="page"
        tone="page"
        title={t("pages.detailLayoutTitle")}
        question={t("pages.detailLayoutSubtitle")}
        coverage={detail
          ? pageCoverage(sections, {
              kind: "notRetained",
              reason: t("pages.layoutNotRetained"),
            })
          : unadmitted()}
        provenance="decoderNative"
      >
        {detail && pageHasRows(sections)
          ? <ParquetPayloadLayoutCollection page={sections} />
          : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

/**
 * The retained byte sample of one physical Page, re-presented without a read.
 *
 * One bytes card owning its page: the sample is already in hand, so this route
 * performs no I/O and accepts no file offset, and the viewer keeps the back
 * control that returns focus to the trigger the reader left from.
 */
function ParquetStoredPayloadPage({
  ordinal,
  rowGroup,
  column,
  page,
  ownerKey,
  subjectKey,
  detailState,
  onBack,
}: {
  ordinal: number;
  rowGroup: number;
  column: number;
  page?: ParquetPage;
  ownerKey: string;
  subjectKey: string;
  detailState: InspectionPageDetailState | null;
  onBack?(): void;
}) {
  const { formats, t } = useI18n();
  const detail = page
    ? matchingParquetPageDetailState(detailState, page, subjectKey)?.data ?? null
    : null;
  const identity = (
    <AccountSubjectBar
      icon="dataFile"
      tone="data"
      kind={t("pages.detailStorage")}
      name={t("pages.pageLabel", { ordinal })}
      address={page
        ? t("pages.pageAddress", {
            rowGroup,
            column,
            offset: formats.bytes(page.offset),
          })
        : undefined}
    />
  );
  const back = onBack ?? (() => undefined);

  if (!detail) {
    return (
      <AccountGridPage
        pageKey={`parquet:page-stored-payload:${rowGroup}:${column}:${ordinal}`}
        className="parquet-stored-payload-page"
        identity={identity}
      >
        {/* Nothing failed: the bounded sample is admitted by Page Introspect
          * and this reader has not invoked it. Without a viewer to carry the
          * way back, the card's own action slot holds it. */}
        <AccountCard
          id="parquet-page-stored-payload"
          wide
          icon="dataFile"
          tone="data"
          title={t("introspect.bytesUnavailableTitle")}
          question={t("introspect.bytesUnavailableMessage")}
          coverage={{ kind: "onDemand", reason: t("pages.introspectToAdmit") }}
          actions={(
            <button
              type="button"
              className="byte-sample-view__back"
              onClick={back}
            >
              {t("pages.byteViewerBack")}
            </button>
          )}
        />
      </AccountGridPage>
    );
  }

  return (
    <AccountGridPage
      pageKey={`parquet:page-stored-payload:${rowGroup}:${column}:${ordinal}`}
      className="parquet-stored-payload-page"
      identity={identity}
    >
      <AccountCard
        id="parquet-page-stored-payload"
        wide
        icon="dataFile"
        tone="data"
        title={t("pages.detailOnDiskPayload")}
        question={t("pages.detailOnDiskPayloadNote")}
        coverage={{
          kind: "sample",
          sampledBytes: detail.storage.sampledBytes,
          totalBytes: detail.header.compressedBytes,
          truncated: detail.storage.sampleTruncated,
        }}
        provenance="sourceArtifact"
        focusable={false}
      >
        <ByteSampleView
          evidence={storedByteSample(detail, t)}
          returnFocusId={page
            ? pageStoredBytesTriggerId(
                parquetPageDetailIdentity(ownerKey, subjectKey, page),
              )
            : undefined}
          onBack={back}
        />
      </AccountCard>
    </AccountGridPage>
  );
}

function ParquetColumnChunkCollection({
  page,
  rowGroup,
  onSelect,
  onPageChange,
  scrollTop,
  onScrollTopChange,
}: {
  page: BoundedPage<ColumnChunk> | null;
  rowGroup: number;
  onSelect(chunk: ColumnChunk): void;
  onPageChange(offset: number): void | Promise<void>;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { formats, t } = useI18n();
  const measured = evidenceColumns(formats);
  const columns: VirtualColumn<ColumnChunk>[] = [
    { key: "ordinal", label: t("columns.ordinal"), width: 84, minWidth: 70, maxWidth: 120, align: "end", tone: "column-chunk", sortValue: (chunk) => chunk.ordinal, render: (chunk) => <code>#{chunk.ordinal}</code> },
    { key: "path", label: t("columns.path"), width: 220, minWidth: 150, maxWidth: 460, grow: 2, sortValue: (chunk) => chunk.path, render: (chunk) => <DrillLink aria-label={t("columns.open", { path: chunk.path })} onClick={() => onSelect(chunk)}><span className="field-symbol">F</span><span>{chunk.path}</span></DrillLink> },
    { key: "type", label: t("columns.physicalLogical"), width: 220, minWidth: 150, maxWidth: 420, grow: 1, sortValue: (chunk) => chunk.physicalType, render: (chunk) => <StorageTypePair physical={chunk.physicalType} logical={chunk.logicalType} scrollable /> },
    measured.number({ key: "values", label: t("columns.values"), width: 116, minWidth: 90, maxWidth: 180, value: (chunk) => chunk.values }),
    { key: "codec", label: t("columns.codec"), width: 130, minWidth: 100, maxWidth: 200, sortValue: (chunk) => chunk.codec, render: (chunk) => <StorageCodecTag codec={chunk.codec} /> },
    measured.bytes({ key: "compressed", label: t("columns.compressed"), width: 118, minWidth: 94, maxWidth: 180, value: (chunk) => chunk.compressedBytes }),
    { key: "ratio", label: t("columns.ratio"), width: 84, minWidth: 68, maxWidth: 130, align: "end", sortValue: (chunk) => compressionRatio(chunk.uncompressedBytes, chunk.compressedBytes), render: (chunk) => <CompressionRatioIndicator ratio={compressionRatio(chunk.uncompressedBytes, chunk.compressedBytes)} value={formats.ratio(chunk.uncompressedBytes, chunk.compressedBytes)} /> },
    { key: "range", label: t("columns.minMax"), width: 200, minWidth: 140, maxWidth: 400, grow: 1, sortValue: (chunk) => chunk.min, render: (chunk) => <ColumnChunkRange chunk={chunk} /> },
    { key: "index", label: t("columns.index"), width: 118, minWidth: 96, maxWidth: 180, sortValue: (chunk) => chunk.columnIndex, render: (chunk) => <AvailabilityReading value={chunk.columnIndex} /> },
    measured.bytes({ key: "data-offset", label: t("columns.dataOffset"), width: 128, minWidth: 96, maxWidth: 190, value: (chunk) => chunk.dataOffset }),
  ];
  return (
    <AccountCollection
      ariaLabel={t("columns.ariaLabel", { rowGroup })}
      page={page}
      columns={columns}
      rowKey={(chunk) => `${chunk.rowGroup}-${chunk.ordinal}`}
      emptyLabel={t("columns.empty")}
      previousLabel={t("columns.previousPage")}
      nextLabel={t("columns.nextPage")}
      onPageChange={onPageChange}
      scrollTop={scrollTop}
      onScrollTopChange={onScrollTopChange}
    />
  );
}

function ParquetPageCollection({
  page,
  rowGroup,
  column,
  onSelect,
  onPageChange,
  scrollTop,
  onScrollTopChange,
}: {
  page: BoundedPage<ParquetPage> | null;
  rowGroup: number;
  column: number;
  onSelect(item: ParquetPage): void;
  onPageChange(offset: number): void | Promise<void>;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { formats, t } = useI18n();
  const measured = evidenceColumns(formats);
  const columns: VirtualColumn<ParquetPage>[] = [
    { key: "ordinal", label: t("pages.physicalPage"), width: 118, minWidth: 96, maxWidth: 180, tone: "page", sortValue: (item) => item.ordinal, render: (item) => <DrillLink aria-label={t("pages.openPage", { ordinal: item.ordinal })} onClick={() => onSelect(item)}><code>#{item.ordinal}</code></DrillLink> },
    { key: "kind", label: t("pages.kind"), width: 150, minWidth: 112, maxWidth: 220, grow: 1, sortValue: (item) => item.kind, render: (item) => <ParquetPageKindBadge kind={item.kind} /> },
    measured.number({ key: "dataOrdinal", label: t("pages.dataPageOrdinal"), width: 112, minWidth: 96, maxWidth: 180, value: (item) => item.dataPageOrdinal }),
    { key: "encoding", label: t("pages.encoding"), width: 132, minWidth: 100, maxWidth: 220, sortValue: (item) => item.encoding, render: (item) => item.encoding ? <StorageEncodingTag encoding={item.encoding} /> : "—" },
    { key: "rowRange", label: t("pages.logicalRows"), width: 160, minWidth: 124, maxWidth: 280, grow: 2, sortValue: (item) => item.firstRowIndex, render: (item) => <PageRowRange page={item} /> },
    measured.number({ key: "values", label: t("pages.values"), width: 96, minWidth: 76, maxWidth: 160, value: (item) => item.numValues }),
    measured.bytes({ key: "compressed", label: t("pages.compressedBytes"), width: 116, minWidth: 94, maxWidth: 180, value: (item) => item.compressedBytes }),
    measured.bytes({ key: "uncompressed", label: t("pages.uncompressedBytes"), width: 124, minWidth: 100, maxWidth: 190, value: (item) => item.uncompressedBytes }),
    measured.bytes({ key: "header", label: t("pages.headerBytes"), width: 104, minWidth: 84, maxWidth: 170, value: (item) => item.headerBytes }),
    measured.bytes({ key: "offset", label: t("pages.fileOffset"), width: 118, minWidth: 92, maxWidth: 180, value: (item) => item.offset }),
  ];
  return (
    <AccountCollection
      ariaLabel={t("pages.ariaLabel", { rowGroup, column })}
      page={page}
      columns={columns}
      rowKey={(item) => `${item.rowGroup}-${item.column}-${item.ordinal}`}
      onSelect={onSelect}
      emptyLabel={t("pages.empty")}
      previousLabel={t("pages.previousPage")}
      nextLabel={t("pages.nextPage")}
      onPageChange={onPageChange}
      scrollTop={scrollTop}
      onScrollTopChange={onScrollTopChange}
    />
  );
}

function ParquetPayloadLayoutCollection({
  page,
}: {
  page: BoundedPage<ParquetPageLayoutSection> | null;
}) {
  const { formats, t } = useI18n();
  return (
    <AccountCollection
      ariaLabel={t("pages.detailLayoutAria")}
      page={page}
      columns={pagePayloadLayoutColumns(formats, t)}
      rowKey={(section) => `${section.kind}-${section.decompressedOffset}`}
      emptyLabel={t("pages.detailLayoutEmpty")}
      previousLabel={t("pages.previousLayoutPage")}
      nextLabel={t("pages.nextLayoutPage")}
    />
  );
}

interface FlatSchemaField {
  field: SchemaField;
  depth: number;
  path: string;
  parentId: string | null;
  hasChildren: boolean;
}

/**
 * The schema disclosure tree, inside the one card that IS the schema page.
 *
 * The tree keeps its own keyboard contract — a disclosure button per group with
 * its expanded state, a drill on every field name, and the table's sibling sort
 * that keeps each visible subtree contiguous — and takes its height from the
 * card rather than from a route-level oracle.
 */
function SchemaFieldTree({
  rows,
  expanded,
  onToggleField,
  onOpenField,
  scrollTop,
  onScrollTopChange,
}: {
  rows: FlatSchemaField[];
  expanded: Set<string>;
  onToggleField(fieldId: string): void;
  onOpenField?(fieldId: string): void;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { t } = useI18n();
  const focused = useAccountCardFocused();
  const height: ViewportHeight = focused
    ? "fill"
    : GRID_CELL_ROWS * accountRowHeight();
  const columns: VirtualColumn<FlatSchemaField>[] = [
    {
      key: "field",
      label: t("schema.fieldPath"),
      width: "280px",
      minWidth: 200,
      maxWidth: 520,
      grow: 2,
      sortValue: (item) => item.path,
      render: (item) => (
        <div
          className="schema-field"
          style={{ paddingLeft: 8 + item.depth * 18 }}
        >
          {item.hasChildren ? (
            <button
              type="button"
              className="disclosure"
              aria-label={t(expanded.has(item.field.id)
                ? "schema.collapseField"
                : "schema.expandField", { path: item.path })}
              aria-expanded={expanded.has(item.field.id)}
              onClick={(event) => {
                event.stopPropagation();
                onToggleField(item.field.id);
              }}
            >
              {expanded.has(item.field.id) ? "⌄" : "›"}
            </button>
          ) : <span className="disclosure is-leaf">·</span>}
          {onOpenField ? (
            <DrillLink
              className="schema-field__open"
              aria-label={t("schema.openField", { path: item.path })}
              onClick={() => onOpenField(item.field.id)}
            >
              <span className="field-symbol">{item.hasChildren ? "G" : "F"}</span>
              <span>{item.field.name}</span>
            </DrillLink>
          ) : (
            <>
              <span className="field-symbol">{item.hasChildren ? "G" : "F"}</span>
              <span>{item.field.name}</span>
            </>
          )}
        </div>
      ),
    },
    { key: "logical", label: t("schema.logicalType"), width: "240px", minWidth: 150, maxWidth: 420, grow: 1, sortValue: (item) => item.field.logicalType, render: (item) => <StorageTypeTag value={item.field.logicalType} layer="logical" /> },
    { key: "physical", label: t("schema.physicalType"), width: "190px", minWidth: 130, maxWidth: 280, sortValue: (item) => item.field.physicalType, render: (item) => <StorageTypeTag value={item.field.physicalType} layer="physical" /> },
    // Repetition is a declared property of the field, not a judgement about it,
    // so it reads as text here exactly as it does in the field ledger. A Tag
    // toned off the value said REQUIRED and OPTIONAL differ in standing, when
    // they only differ in what the schema declares.
    { key: "repetition", label: t("schema.repetition"), width: "112px", minWidth: 92, maxWidth: 180, sortValue: (item) => item.field.repetition, render: (item) => item.field.repetition },
    { key: "id", label: t("schema.fieldId"), width: "80px", minWidth: 64, maxWidth: 120, align: "end", sortValue: (item) => item.field.fieldId, render: (item) => item.field.fieldId ?? "—" },
  ];

  return (
    <VirtualTable
      ariaLabel={t("schema.ariaLabel")}
      columns={columns}
      rows={rows}
      rowKey={(item) => item.field.id}
      hierarchicalSort={{ parentKey: (item) => item.parentId }}
      onSelect={onOpenField ? (item) => onOpenField(item.field.id) : undefined}
      scrollTop={scrollTop}
      onScrollTopChange={onScrollTopChange}
      height={height}
      rowHeight={30}
    />
  );
}

function ColumnChunkRange({ chunk }: { chunk: ColumnChunk }) {
  const label = `${chunk.min} … ${chunk.max}`;
  return <span title={label}>{label}</span>;
}

/**
 * One auxiliary structure's availability inside a table cell.
 *
 * `NotPresent` says the writer wrote no such structure, so it reads as an
 * absent value rather than as a missing read.
 */
function AvailabilityReading({ value }: { value: ColumnChunk["columnIndex"] }) {
  const { t } = useI18n();
  if (value === "NotPresent") {
    return <span className="muted">{t("availability.notPresent")}</span>;
  }
  if (value === "Loaded") {
    return <Tag tone="positive">{t("availability.loaded")}</Tag>;
  }
  return <span>{t("availability.notLoaded")}</span>;
}

/**
 * The retained Row Group window as a bounded page.
 *
 * The Parquet Session keeps the window as four sibling fields rather than as a
 * `BoundedPage`; folding them together here is what lets the card state its
 * coverage with the same function every other format's collection uses.
 */
function rowGroupWindow(data: ParquetInspectorData): BoundedPage<RowGroup> | null {
  // Without an Overview this arena has not been read at all, and an empty
  // window would state a file that declares no Row Groups.
  const retained = data.rowGroups.length > 0 || data.rowGroupTotal > 0;
  if (!retained && !data.overview) return null;
  return {
    offset: data.rowGroupOffset,
    limit: data.rowGroupLimit,
    total: data.rowGroupTotal,
    items: data.rowGroups,
  };
}

function schemaFieldRows(
  field: SchemaField,
  path: string,
  t: Translate,
): EvidenceRow[] {
  return [
    { term: t("schema.fieldPath"), rank: "lead", value: { kind: "code", value: path } },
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
    // Repetition is a declared property of the field, not a judgement about it.
    { term: t("schema.repetition"), value: { kind: "text", value: field.repetition } },
    {
      term: t("schema.fieldId"),
      rank: "trace",
      value: field.fieldId === undefined
        ? { kind: "missing", label: t("schema.fieldIdNotReported") }
        : { kind: "code", value: String(field.fieldId) },
    },
  ];
}

function flattenSchema(schema: SchemaField[], expanded: Set<string>) {
  const result: FlatSchemaField[] = [];
  const walk = (
    fields: SchemaField[],
    depth: number,
    prefix: string,
    parentId: string | null,
  ) => {
    fields.forEach((field) => {
      const path = prefix ? `${prefix}.${field.name}` : field.name;
      const hasChildren = Boolean(field.children?.length);
      result.push({ field, depth, path, parentId, hasChildren });
      if (hasChildren && expanded.has(field.id)) {
        walk(field.children ?? [], depth + 1, path, field.id);
      }
    });
  };
  walk(schema, 0, "", null);
  return result;
}

/** Every node the footer declared, including the ones a collapsed group hides. */
function countSchemaNodes(fields: readonly SchemaField[]): number {
  return fields.reduce(
    (total, field) => total + 1 + countSchemaNodes(field.children ?? []),
    0,
  );
}
