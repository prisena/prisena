import { useI18n } from "../../i18n";
import type { QueryResult } from "../../types";
import { ContextRail } from "../primitives/ContextRail";
import { Tag } from "../primitives/Tag";

export function RunResultContextRail({
  sourceName, query,
}: {
  sourceName: string;
  query: QueryResult;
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
              captured: formats.number(query.rows.length),
              total: formats.number(query.totalRows),
            }),
          },
        },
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
