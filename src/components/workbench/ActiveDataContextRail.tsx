import { useI18n, type MessageKey } from "../../i18n";
import { BUILD_QUERY } from "../../buildSelection";
import { pageWindow } from "../../shared/paging";
import type {
  InspectionPreviewState,
  InspectionPreviewSemantics,
} from "../../types";
import { Pager } from "../table/Pager";
import {
  ParquetPhysicalValueProvenance,
  parquetRowRangeSourceLabel,
} from "../parquet/ParquetDetailInspector";
import {
  OrcStreamKindBadge,
  orcStreamKindLabel,
  orcStreamSectionLabel,
} from "../orc/OrcStreamKindBadge";
import { StorageTypeTag } from "../primitives/StorageSemantics";
import { DrillLink } from "../primitives/DrillLink";
import { Tag } from "../primitives/Tag";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import type { ActivePreviewContext } from "./activeTabTools";
import type {
  ActiveOrcStreamDetailContext,
  ActivePageDetailContext,
} from "./activeTabTools";
import { PreviewScopeTrail } from "./PreviewScopeTrail";
import { ContextRail, type ContextRailFact } from "../primitives/ContextRail";
import {
  inspectionPreviewNextOffset,
  inspectionPreviewPreviousOffset,
} from "../../workbench/previewScope";

/**
 * File Preview context stays separate from Run Result at the public seam;
 * both rails reuse the same private presentation frame below.
 */
export function ActivePreviewContextRail({
  context,
  onPageChange,
  onDismiss,
  onOpenRowGroup,
}: {
  context: ActivePreviewContext;
  onPageChange(offset: number): void;
  onDismiss(): void;
  onOpenRowGroup?(rowGroup: number): void;
}) {
  const { formats, t } = useI18n();
  const data = context.preview.data;
  const window = data?.kind === "rows"
    ? pageWindow({
        offset: data.offset,
        limit: data.limit,
        total: data.total,
        itemCount: data.rows.length,
        nextOffset: data.offset + data.rows.length,
      })
    : null;
  const previewColumn = data?.kind === "rows" ? data.columns[0] : undefined;
  const rowGroups = context.showRowGroupColumn && data?.kind === "rows" && data.positions.kind === "parquet"
    ? [...new Set(data.positions.rowGroupOrdinals)].sort((a, b) => a - b)
    : [];
  const facts: ContextRailFact[] = [
    {
      label: t("preview.scope"),
      value: {
        kind: "rendered",
        label: t("preview.scope"),
        content: <PreviewScopeTrail
          scope={context.preview.scope}
          scopeDisplay={context.scopeDisplay}
        />,
      },
    },
    {
      label: t("preview.window"),
      value: {
        kind: "text",
        value: previewWindowLabel(context.preview, formats.number, t),
      },
    },
    ...(rowGroups.length > 0 ? [{
      label: t("preview.rowGroupsInWindow"),
      value: {
        kind: "rendered" as const,
        label: t("preview.rowGroupsInWindow"),
        content: (
          <div className="preview-row-group-links">
            {rowGroups.map((rowGroup) => {
              const label = t("inspector.rowGroup", { rowGroup: formats.number(rowGroup) });
              const identity = (
                <span className="preview-row-group-identity" title={label}>
                  <WorkbenchIcon name="rowGroup" />
                  <span>{label}</span>
                </span>
              );
              return onOpenRowGroup ? (
                <DrillLink key={rowGroup} aria-label={t("preview.openRowGroup", { rowGroup })} onClick={() => onOpenRowGroup(rowGroup)}>
                  {identity}
                </DrillLink>
              ) : <span key={rowGroup}>{identity}</span>;
            })}
          </div>
        ),
      },
    }] : []),
    ...(data?.kind === "rows"
      ? [
          {
            label: t("preview.columns"),
            value: {
              kind: "text" as const,
              value: t(data.semantics === "paimonLogicalRows" ? "preview.logicalColumnCapture" : "preview.columnCapture", {
                captured: formats.number(data.capturedColumns),
                total: formats.number(data.totalColumns),
              }),
            },
          },
          ...(data.columns.length === 1
            ? [
                {
                  label: t("preview.column"),
                  value: previewColumn
                    ? { kind: "code" as const, value: previewColumn.name }
                    : { kind: "missing" as const, label: t("inspector.notReported") },
                },
                {
                  label: t("preview.dataType"),
                  value: previewColumn
                    ? {
                        kind: "rendered" as const,
                        label: previewColumn.type,
                        content: (
                          <span className="preview-data-type">
                            <WorkbenchIcon name="columnChunk" />
                            <StorageTypeTag value={previewColumn.type} family={previewColumn.typeFamily} layer="logical" />
                          </span>
                        ),
                      }
                    : { kind: "missing" as const, label: t("inspector.notReported") },
                },
              ]
            : []),
          ...(data.positions.kind === "parquet" && data.positions.rowRangeSource
            ? [{
                label: t("pages.rowRangeSource"),
                value: {
                  kind: "text" as const,
                  value: parquetRowRangeSourceLabel(data.positions.rowRangeSource, t),
                },
              }]
            : []),
          ...(data.byteLimited
            ? [{
                label: t("preview.capture"),
                value: {
                  kind: "status" as const,
                  label: t("preview.byteLimited"),
                  tone: "warning" as const,
                },
              }]
            : []),
        ]
      : []),
    {
      label: t("evidence.revision"),
      value: { kind: "code", value: context.sourceRevision },
    },
  ];
  return (
    <ContextRail
      ariaLabel={t("preview.context")}
      icon="preview"
      title={t("preview.title")}
      sourceName={context.fileName ?? context.sourceName}
      facts={facts}
      dismiss={{ label: t("preview.close"), onDismiss }}
      navigation={data ? (
        <div className="data-tool-view__context-navigation">
          <Tag tone={data.evidenceOrigin === "native" ? "neutral" : "warning"}>
            {t(data.evidenceOrigin === "native"
              ? "preview.nativeEvidence"
              : "preview.browserMock")}
          </Tag>
          {data.kind === "rows" && window && (
            <Pager
              offset={data.offset}
              limit={data.limit}
              total={data.total}
              totalIsExact={data.totalIsExact}
              itemCount={data.rows.length}
              previousOffset={inspectionPreviewPreviousOffset(context.preview)}
              nextOffset={inspectionPreviewNextOffset(context.preview)}
              nextUnavailableReason={data.totalIsExact === false && inspectionPreviewNextOffset(context.preview) === null
                ? t(BUILD_QUERY ? "preview.limitReached" : "preview.limitReachedWithoutQuery") : undefined}
              subject={t("preview.title")}
              compact
              onPageChange={onPageChange}
            />
          )}
        </div>
      ) : undefined}
    />
  );
}

export function ActivePageDetailContextRail({
  context,
  onDismiss,
}: {
  context: ActivePageDetailContext;
  onDismiss(): void;
}) {
  const { formats, t } = useI18n();
  const detail = context.detailState.data;
  return (
    <ContextRail
      ariaLabel={t("pages.detailDecodedAria")}
      icon="preview"
      title={t("pages.detailDecodedTitle")}
      sourceName={context.sourceName}
      dismiss={{ label: t("pages.closePhysicalEntries"), onDismiss }}
      facts={[
        {
          label: t("preview.scope"),
          value: {
            kind: "rendered",
            label: t("preview.scope"),
            content: <PreviewScopeTrail scope={{
              kind: "page",
              rowGroup: context.page.rowGroup,
              column: context.page.column,
              page: context.page.ordinal,
            }} />,
          },
        },
        ...(detail ? [{
          label: t("pages.columnPath"),
          value: { kind: "code" as const, value: detail.columnPath },
        }, {
          label: t("pages.detailDecodedTitle"),
          value: detail.decodedEntries.status === "available"
            ? {
                kind: "text" as const,
                value: t("pages.detailDecodedSubtitle", {
                  captured: formats.number(detail.decodedEntries.items.length),
                  total: formats.number(detail.decodedEntries.total),
                }),
              }
            : {
                kind: "missing" as const,
                label: t("pages.detailDecodedUnavailable"),
              },
        }] : []),
        {
          label: t("evidence.revision"),
          value: { kind: "code", value: context.sourceRevision },
        },
      ]}
      supplement={detail?.decodedEntries.status === "available"
        ? <ParquetPhysicalValueProvenance detail={detail} compact />
        : undefined}
    />
  );
}

export function ActiveOrcStreamDetailContextRail({
  context,
  onPageChange,
  onDismiss,
}: {
  context: ActiveOrcStreamDetailContext;
  onPageChange(offset: number): void;
  onDismiss(): void;
}) {
  const { formats, t } = useI18n();
  const detail = context.detailState.data;
  const stream = detail?.stream ?? context.streamEvidence;
  const entryCount = detail?.storageEntries.total ?? null;
  const storagePage = detail?.storageEntries;
  const storageWindow = storagePage ? pageWindow({
    offset: storagePage.offset,
    limit: storagePage.limit,
    total: storagePage.total,
    itemCount: storagePage.items.length,
  }) : null;
  return (
    <ContextRail
      ariaLabel={t("orc.physicalEntriesAria")}
      icon="orc"
      title={t("orc.physicalEntriesTitle")}
      sourceName={context.sourceName}
      dismiss={{ label: t("pages.closePhysicalEntries"), onDismiss }}
      facts={[
        {
          label: t("preview.scope"),
          value: {
            kind: "text",
            // Without retained Stream evidence the Column is genuinely unknown,
            // so the scope states the two coordinates the Route does carry
            // rather than spelling the third as a placeholder.
            value: stream
              ? t("orc.streamScope", {
                  stripe: context.stripe,
                  column: stream.columnId,
                  stream: context.stream,
                })
              : t("orc.streamScopeWithoutColumn", {
                  stripe: context.stripe,
                  stream: context.stream,
                }),
          },
        },
        {
          label: t("orc.kind"),
          value: stream
            ? {
                kind: "rendered",
                label: orcStreamKindLabel(stream.kind, t),
                content: <OrcStreamKindBadge kind={stream.kind} />,
              }
            : { kind: "missing", label: t("inspector.notReported") },
        },
        {
          label: t("orc.section"),
          value: stream
            ? { kind: "text", value: orcStreamSectionLabel(stream.section, t) }
            : { kind: "missing", label: t("inspector.notReported") },
        },
        ...(entryCount === null ? [] : [{
          label: t("orc.retainedEntries"),
          value: { kind: "count" as const, value: entryCount },
        }]),
        {
          label: t("evidence.revision"),
          value: { kind: "code", value: context.sourceRevision },
        },
      ]}
      badge={detail?.warnings.length
        ? <Tag tone="warning">{t("orc.warningCount", { count: detail.warnings.length })}</Tag>
        : undefined}
      navigation={storagePage && storageWindow ? (
        <div className="data-tool-view__context-navigation">
          <Pager
            offset={storagePage.offset}
            limit={storagePage.limit}
            total={storagePage.total}
            itemCount={storagePage.items.length}
            subject={t("orc.storageEntriesAria")}
            compact
            onPageChange={onPageChange}
          />
        </div>
      ) : undefined}
    />
  );
}

function previewWindowLabel(
  preview: InspectionPreviewState,
  formatNumber: (value: number) => string,
  t: (key: MessageKey, params?: Record<string, string | number>) => string,
): string {
  if (preview.loading || (!preview.data && !preview.error)) return t("preview.loading");
  if (preview.error) return t("preview.failed");
  if (preview.data?.kind === "unavailable") return t("preview.unavailable");
  const data = preview.data;
  if (!data) return t("preview.loading");
  // Zero-based and inclusive, like the rows, the coverage chip and `pageWindow`.
  // This was the last one-based reading in the app: the "Window" fact read
  // `1–50 of 320` six lines under a Pager in the same aside reading `0–49`.
  const window = pageWindow({
    offset: data.offset,
    limit: data.limit,
    total: data.total,
    itemCount: data.rows.length,
  });
  const first = window.first;
  const last = window.last;
  const semanticsKey: Record<InspectionPreviewSemantics, MessageKey> = {
    logicalRows: "preview.semanticsLogicalRows",
    columnValues: "preview.semanticsColumnValues",
    pageRows: "preview.semanticsPageRows",
    physicalFileRows: "preview.semanticsPhysicalFileRows",
    paimonLogicalRows: "preview.semanticsPaimonLogicalRows",
  };
  return t(window.isEmpty ? "preview.rangeEmpty" : data.totalIsExact === false ? "preview.rangeMore" : "preview.range", {
    first: formatNumber(first),
    last: formatNumber(last),
    total: formatNumber(data.total),
    semantics: t(semanticsKey[data.semantics]),
  });
}
