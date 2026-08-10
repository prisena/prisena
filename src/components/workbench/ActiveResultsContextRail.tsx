import type { KeyboardEvent, ReactNode } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type {
  InspectionPreviewState,
  ParquetPreviewScope,
  ParquetPreviewSemantics,
} from "../../types";
import { SqlHighlightedCode } from "../SqlEditor";
import { Tag } from "../primitives/Tag";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import type { ActiveResultsContext } from "./activeResultsContext";

/**
 * The one context-rail implementation for every bounded Results projection.
 * Its small interface keeps Run and current-data facts at the existing typed
 * Results seam instead of asking callers to assemble parallel markup.
 */
export function ActiveResultsContextRail({
  context,
  controls,
}: {
  context: ActiveResultsContext;
  controls?: ReactNode;
}) {
  const { formats, t } = useI18n();

  if (context.kind === "filePreview") {
    const facts = [
      {
        label: t("results.scope"),
        value: previewScopeLabel(context.preview.scope, t),
      },
      {
        label: t("results.window"),
        value: previewWindowLabel(context.preview, formats.number, t),
      },
      {
        label: t("evidence.revision"),
        value: <code>{context.sourceRevision}</code>,
      },
    ];
    return (
      <ContextRail
        ariaLabel={t("results.previewContext")}
        title={t("preview.title")}
        sourceName={context.sourceName}
        facts={facts}
        controls={controls}
        badge={<Tag tone="accent">{t("preview.notRunShort")}</Tag>}
      />
    );
  }

  const { query } = context;
  return (
    <ContextRail
      ariaLabel={t("results.queryContext")}
      title={t(context.kind === "runSnapshot"
        ? "evidence.runSnapshot"
        : "evidence.latestRun")}
      sourceName={context.sourceName}
      facts={[
        {
          label: t("run.summaryTitle"),
          value: <code>{query.runId}</code>,
        },
        {
          label: t("run.rows"),
          value: t("results.captureSummary", {
            captured: formats.number(query.rows.length),
            total: formats.number(query.totalRows),
          }),
        },
        {
          label: t("run.duration"),
          value: formats.duration(query.durationMs),
        },
      ]}
      sql={{ label: t("results.queryText"), text: query.sql }}
      badge={<Tag tone="accent">{t("results.boundedPreview")}</Tag>}
    />
  );
}

function ContextRail({
  ariaLabel,
  title,
  sourceName,
  facts,
  sql,
  controls,
  badge,
}: {
  ariaLabel: string;
  title: string;
  sourceName: string;
  facts: ReadonlyArray<{ label: string; value: ReactNode }>;
  sql?: { label: string; text: string };
  controls?: ReactNode;
  badge: ReactNode;
}) {
  return (
    <aside className="active-results-view__context" aria-label={ariaLabel}>
      <header>
        <span className="active-results-view__context-icon" aria-hidden="true">
          <WorkbenchIcon name="results" />
        </span>
        <div>
          <strong>{title}</strong>
          <span>{sourceName}</span>
        </div>
      </header>
      {sql && (
        <div className="active-results-view__sql">
          <span>{sql.label}</span>
          <SqlHighlightedCode
            className="active-results-view__sql-scroll"
            value={sql.text}
            role="region"
            aria-label={sql.label}
            tabIndex={0}
            onKeyDown={scrollEvidenceRegion}
          />
        </div>
      )}
      {controls && (
        <div className="active-results-view__context-actions">
          {controls}
        </div>
      )}
      <dl>
        {facts.map((fact) => (
          <div key={fact.label}>
            <dt>{fact.label}</dt>
            <dd>{fact.value}</dd>
          </div>
        ))}
      </dl>
      {badge}
    </aside>
  );
}

function scrollEvidenceRegion(event: KeyboardEvent<HTMLPreElement>) {
  const viewport = event.currentTarget;
  const maximumLeft = Math.max(0, viewport.scrollWidth - viewport.clientWidth);
  const maximumTop = Math.max(0, viewport.scrollHeight - viewport.clientHeight);
  let nextLeft = viewport.scrollLeft;
  let nextTop = viewport.scrollTop;

  switch (event.key) {
    case "ArrowLeft":
      nextLeft -= 48;
      break;
    case "ArrowRight":
      nextLeft += 48;
      break;
    case "ArrowUp":
      nextTop -= 32;
      break;
    case "ArrowDown":
      nextTop += 32;
      break;
    case "PageUp":
      nextTop -= viewport.clientHeight;
      break;
    case "PageDown":
      nextTop += viewport.clientHeight;
      break;
    case "Home":
      nextLeft = 0;
      nextTop = 0;
      break;
    case "End":
      nextLeft = maximumLeft;
      nextTop = maximumTop;
      break;
    default:
      return;
  }

  event.preventDefault();
  viewport.scrollLeft = Math.max(0, Math.min(maximumLeft, nextLeft));
  viewport.scrollTop = Math.max(0, Math.min(maximumTop, nextTop));
}

function previewScopeLabel(
  scope: ParquetPreviewScope,
  t: (key: MessageKey, params?: Record<string, string | number>) => string,
): string {
  switch (scope.kind) {
    case "file":
      return t("results.previewScopeFile");
    case "schemaField":
      return t("results.previewScopeSchemaField", { fieldPath: scope.fieldPath });
    case "rowGroup":
      return t("results.previewScopeRowGroup", { rowGroup: scope.rowGroup });
    case "columnChunk":
      return t("results.previewScopeColumnChunk", {
        rowGroup: scope.rowGroup,
        column: scope.column,
      });
    case "page":
      return t("results.previewScopePage", {
        rowGroup: scope.rowGroup,
        column: scope.column,
        page: scope.page,
      });
  }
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
  const first = data.total === 0 ? 0 : data.offset + 1;
  const last = Math.min(data.total, data.offset + data.rows.length);
  const semanticsKey: Record<ParquetPreviewSemantics, MessageKey> = {
    logicalRows: "preview.semanticsLogicalRows",
    columnValues: "preview.semanticsColumnValues",
    pageRows: "preview.semanticsPageRows",
    physicalFileRows: "preview.semanticsPhysicalFileRows",
  };
  return t("preview.range", {
    first: formatNumber(first),
    last: formatNumber(last),
    total: formatNumber(data.total),
    semantics: t(semanticsKey[data.semantics]),
  });
}
