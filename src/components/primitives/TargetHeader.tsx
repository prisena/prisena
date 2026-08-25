import { useI18n } from "../../i18n";
import { Tag } from "./Tag";
import { WorkbenchIcon } from "./WorkbenchIcon";
import { targetKindIcon } from "./targetKindIcon";
import type { FileOverview } from "../../types";

/**
 * The identity band every structure route opens with, whatever the format is.
 *
 * `InspectionTargetIdentity` is already the format-agnostic contract — name,
 * path, revision, size — and every target's overview extends it, so the header
 * reads that contract rather than any one format's shape. A new format gets
 * this band by extending the union and naming an icon in `targetKindIcon`,
 * whose exhaustiveness turns "forgot to" into a type error rather than a blank
 * square.
 *
 * Readiness stays a caller decision. `Metadata ready` is a claim about what was
 * decoded at open, and only the format knows whether its own open succeeded —
 * a Paimon table whose containment walk was rejected must not print it.
 */
export function TargetHeader({
  overview,
  status,
}: {
  overview: FileOverview;
  status?: { label: string; tone: "positive" | "warning" };
}) {
  const { t } = useI18n();
  const remoteAccess = overview.sourceAccess?.kind === "remote"
    ? overview.sourceAccess
    : null;
  const readiness = status ?? {
    label: t("source.metadataReady"),
    tone: "positive" as const,
  };

  return (
    <div className={`source-heading is-${overview.targetKind}`}>
      <div className="file-emblem" aria-hidden="true">
        <WorkbenchIcon name={targetKindIcon[overview.targetKind]} />
      </div>
      <div className="source-heading__copy">
        <div className="eyebrow">{t("source.revision")}</div>
        <h1>{overview.sourceName}</h1>
        <div className="source-path" title={overview.sourcePath}>
          {overview.sourcePath}
        </div>
      </div>
      <div className="source-heading__status">
        <Tag tone={readiness.tone}>{readiness.label}</Tag>
        {remoteAccess && (
          <Tag tone={remoteAccess.httpWarning ? "warning" : "accent"}>
            {remoteAccess.httpWarning
              ? t("source.httpCleartext")
              : t("source.remoteGuarded")}
          </Tag>
        )}
        <span>{overview.sourceRevision}</span>
      </div>
    </div>
  );
}
