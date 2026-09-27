import { useI18n } from "../../i18n";
import { DrillLink } from "./DrillLink";
import { Tag } from "./Tag";
import { WorkbenchIcon } from "./WorkbenchIcon";
import { useRevisionLink } from "./AccountGridPage";
import { targetKindIcon } from "./targetKindIcon";
import type { DocumentOverview } from "../../types";

/**
 * The identity band every structure route opens with, whatever the format is.
 *
 * `InspectionTargetIdentity` is already the format-agnostic contract — name,
 * path, revision, size — and every target's overview extends it, so the header
 * reads that contract rather than any one format's shape. Its emblem is the
 * target plugin manifest's `open.icon` (`targetKindIcon`), so a new format
 * needs no edit here.
 *
 * Silence is the ready state. A page that exists is a Session whose Open
 * published a complete, admitted snapshot (ADR-0050), so a tag saying so would
 * restate the page; it was dropped on 2026-09-06.
 */
export function TargetHeader({
  overview,
}: {
  overview: DocumentOverview;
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
        <WorkbenchIcon name={targetKindIcon(overview.targetKind)} />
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
