import { useMemo } from "react";
import { useI18n } from "../../i18n";
import type { PlanArtifact } from "../../types";
import { VirtualLines, type ViewportHeight } from "../table/VirtualTable";
import { PlanEvidenceBadge } from "./PlanEvidenceBadge";
import { rawLineOfNode } from "./planModel";
import { cx } from "../../shared/classNames";

/**
 * One phase's authoritative Raw text, bounded at its stated byte limit. When
 * the text is cut, it says so and — where the Run's Profile reads its
 * metrics — points there, since every observation is in Profile and no
 * metric is ever parsed from Raw (ADR-0180 decision 14).
 */
export function PlanRawView({
  artifact,
  height,
  markedNodeId = null,
  onShowProfile = null,
}: {
  artifact: PlanArtifact;
  height: ViewportHeight;
  /**
   * The operator whose line the reader asked for from the quick look: its line
   * is brought into view and marked, or the text says it cannot locate it.
   */
  markedNodeId?: string | null;
  /** Show the Run's Profile, which holds every metric a cut Raw text lacks. */
  onShowProfile?: (() => void) | null;
}) {
  const { formats, t } = useI18n();
  const markedLine = useMemo(
    () => markedNodeId === null ? null : rawLineOfNode(artifact, markedNodeId),
    [artifact, markedNodeId],
  );
  return (
    <section
      className={cx("plan-raw-view", height === "fill" && "is-fill")}
      role="region"
      aria-label={t("plan.rawAria", { phase: artifact.phase.nativeName })}
    >
      <div className="plan-raw-view__meta">
        <PlanEvidenceBadge provenance="authoritative">
          {t("plan.rawAuthoritative")}
        </PlanEvidenceBadge>
        <span>{artifact.raw.mediaType}</span>
        <span>
          {t("plan.rawBytes", {
            captured: formats.bytes(artifact.raw.capturedBytes),
            original: formats.bytes(artifact.raw.originalBytes),
          })}
        </span>
        {artifact.raw.completeness === "truncated" && (
          <strong>{t("plan.truncatedEvidence")}</strong>
        )}
        {artifact.raw.completeness === "truncated" && onShowProfile !== null && (
          <button type="button" className="control-button plan-raw-view__profile" onClick={onShowProfile}>
            {t("plan.rawCutShowProfile")}
          </button>
        )}
        {markedNodeId !== null && markedLine === null && (
          <span className="plan-raw-view__unlocated" role="status">{t("plan.rawLineUnlocated")}</span>
        )}
      </div>
      <VirtualLines
        text={artifact.raw.text}
        height={height}
        markedLine={markedLine}
        ariaLabel={t("plan.rawViewportAria", { phase: artifact.phase.nativeName })}
      />
    </section>
  );
}
