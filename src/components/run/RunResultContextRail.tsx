import { useI18n } from "../../i18n";
import type { QueryRun } from "../../types";
import { ContextRail } from "../primitives/ContextRail";
import { Tag } from "../primitives/Tag";

export function RunResultContextRail({
  sourceName, query,
}: {
  sourceName: string;
  query: QueryRun;
}) {
  const { formats, t } = useI18n();
  const targetBinding = query.targetBinding;
  const remoteAccess = targetBinding?.sourceAccess?.kind === "remote"
    ? targetBinding.sourceAccess
    : null;
  const remoteSummary = query.remoteReadSummary;
  return (
    <ContextRail
      ariaLabel={t("runResult.context")}
      icon="results"
      title={t("evidence.runSnapshot")}
      sourceName={sourceName}
      facts={[
        {
          label: t("run.summaryTitle"),
          value: { kind: "code", value: query.runId },
        },
        {
          label: t("run.rows"),
          value: {
            kind: "text",
            value: t("results.captureSummary", {
              captured: formats.number(query.coverage.retainedRows),
              total: formats.number(query.totalRows),
            }),
          },
        },
        // Which bound held the capture back, so a short window never reads
        // as the whole result.
        ...(query.coverage.rowLimited
          ? [{
              label: t("results.captureBound"),
              value: {
                kind: "status" as const,
                label: t("results.rowBound", { limit: formats.number(query.coverage.rowLimit) }),
                tone: "warning" as const,
              },
            }]
          : []),
        ...(query.coverage.byteLimited
          ? [{
              label: t("results.captureBound"),
              value: {
                kind: "status" as const,
                label: t("results.payloadBound", { bytes: formats.bytes(query.coverage.payloadLimitBytes) }),
                tone: "warning" as const,
              },
            }]
          : []),
        ...(query.coverage.truncatedCells > 0
          ? [{
              label: t("results.cellBound"),
              value: {
                kind: "text" as const,
                value: t("results.truncatedCells", {
                  count: formats.number(query.coverage.truncatedCells),
                  limit: formats.number(query.coverage.cellCharacterLimit),
                }),
              },
            }]
          : []),
        {
          label: t("run.duration"),
          value: { kind: "text", value: formats.duration(query.durationMs) },
        },
        ...(targetBinding
          ? [{
              label: t("workspace.targetRevision"),
              value: { kind: "code" as const, value: targetBinding.sourceRevision },
            }]
          : []),
        ...(remoteAccess
          ? [
              {
                label: t("overview.sourceAccess"),
                value: { kind: "text" as const, value: remoteAccess.connectionName },
              },
              {
                label: t("overview.connectionRevision"),
                value: {
                  kind: "code" as const,
                  value: remoteAccess.connectionRevision,
                },
              },
              {
                label: t("overview.guardStrength"),
                value: {
                  kind: "text" as const,
                  value: t(
                    remoteAccess.guardStrength === "versionQualified"
                      ? "overview.versionQualified"
                      : "overview.etagConditioned",
                  ),
                },
              },
            ]
          : []),
        ...(remoteSummary
          ? [
              {
                label: t("overview.remoteRequests"),
                value: {
                  kind: "text" as const,
                  value: t("overview.remoteRequestsSummary", {
                    logical: formats.number(remoteSummary.logicalRequests),
                    attempts: formats.number(remoteSummary.httpAttempts),
                  }),
                },
              },
              {
                label: t("overview.remoteBytes"),
                value: {
                  kind: "text" as const,
                  value: t("overview.remoteBytesSummary", {
                    admitted: formats.bytes(remoteSummary.admittedSourceBytes),
                    wire: formats.bytes(remoteSummary.wireBodyBytes),
                  }),
                },
              },
            ]
          : []),
      ]}
      sql={{ label: t("runResult.queryText"), text: query.sql }}
      badge={(
        <div className="data-tool-view__context-badges">
          {remoteAccess?.httpWarning && (
            <span data-run-http-warning="true">
              <Tag tone="warning">{t("source.httpCleartext")}</Tag>
            </span>
          )}
          <Tag tone="accent">{t("results.boundedPreview")}</Tag>
        </div>
      )}
    />
  );
}
