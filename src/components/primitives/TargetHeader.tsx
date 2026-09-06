import { useI18n } from "../../i18n";
import { DrillLink } from "./DrillLink";
import { Tag } from "./Tag";
import { WorkbenchIcon } from "./WorkbenchIcon";
import { useRevisionLink } from "./AccountGridPage";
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
 * Readiness stays a caller decision, and silence is the ready state. A page
 * that exists is a Session whose Open published a complete, admitted snapshot
 * (ADR-0050), so a tag saying so restated the page; it was dropped on
 * 2026-09-06. What a caller can still say is that readiness is *qualified* —
 * a Paimon table whose containment walk refused an artifact, a Delta log whose
 * actions are incomplete, a Hudi remeasurement that disagrees — and only the
 * format knows that, so the tag renders only when a caller states it.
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
  // The hash is the one string on this band that explains nothing about
  // itself, so where a host can say what it is, it becomes the way there
  // (ADR-0109). Without a host the span stays a span.
  const openRevision = useRevisionLink();
  return (
    <div className={`source-heading is-${overview.targetKind}`}>
      <div className="file-emblem" aria-hidden="true">
        <WorkbenchIcon name={targetKindIcon[overview.targetKind]} />
      </div>
      <div className="source-heading__copy">
        <div className="eyebrow">{t("source.revision")}</div>
        <h1>{overview.sourceName}</h1>
        {/* The address line: where the bytes live, and which Revision of them
          * this Session is bound to. The hash is an address, not a status, so
          * it sits with the path — and the path, not the hash, is what gives
          * way when the line runs out of room. */}
        <div className="source-address">
          <span className="source-path" title={overview.sourcePath}>
            {overview.sourcePath}
          </span>
          {openRevision ? (
            <DrillLink
              className="source-revision"
              aria-label={t("source.openRevision")}
              onClick={openRevision}
            >
              {overview.sourceRevision}
            </DrillLink>
          ) : (
            <span className="source-revision">{overview.sourceRevision}</span>
          )}
        </div>
      </div>
      {/* Status is chrome: tags only, centred on the same axis as the emblem
        * and the page's actions. */}
      <div className="source-heading__status">
        {status && <Tag tone={status.tone}>{status.label}</Tag>}
        {remoteAccess && (
          <Tag tone={remoteAccess.httpWarning ? "warning" : "accent"}>
            {remoteAccess.httpWarning
              ? t("source.httpCleartext")
              : t("source.remoteGuarded")}
          </Tag>
        )}
      </div>
    </div>
  );
}
