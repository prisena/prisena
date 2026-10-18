import { useMemo } from "react";
import { useI18n } from "../../i18n";
import type { PlanArtifact } from "../../types";
import { VirtualLines, type ViewportHeight } from "../table/VirtualTable";
import { PlanEvidenceBadge } from "./PlanEvidenceBadge";
import { rawLineOfNode } from "./planModel";
import { cx } from "../../shared/classNames";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";

/**
 * One phase's authoritative Raw text, bounded at its stated byte limit. When
 * the text is cut, its end says so where it ends (#655 Q3): the limit, the
 * full length, the operator it was cut in when its lines locate one, and —
 * where the Run's Profile reads its metrics — that every operator and metric
 * is there, since no metric is ever parsed from Raw (ADR-0180 decision 14).
 */
export function PlanRawView({
  artifact,
  height,
  markedNodeId = null,
  onShowProfile = null,
  limitBytes = null,
  cut = null,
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
  /** The Raw text's byte limit, as the Run's plan evidence states it. */
  limitBytes?: number | null;
  /** The operator a cut text stopped in or before, read from its lines; `null` where none is located. */
  cut?: { readonly operator: string; readonly instance: number; readonly partway: boolean } | null;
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
      {artifact.raw.completeness === "truncated" && (
        <div className="plan-raw-view__cut" role="note">
          <WorkbenchIcon name="unavailable" />
          <span>
            {(() => {
              const params = {
                limit: limitBytes === null ? formats.bytes(artifact.raw.capturedBytes) : formats.bytes(limitBytes),
                captured: formats.bytes(artifact.raw.capturedBytes),
                original: formats.bytes(artifact.raw.originalBytes),
              };
              return cut === null ? t("plan.rawCutUnlocated", params)
                : t(cut.partway ? "plan.rawCutPartway" : "plan.rawCutBefore", {
                    ...params, operator: cut.operator, instance: formats.number(cut.instance),
                  });
            })()}
            {onShowProfile !== null && ` ${t("plan.rawCutInProfile")}`}
          </span>
          {onShowProfile !== null && (
            <button type="button" className="control-button plan-raw-view__profile" onClick={onShowProfile}>
              {t("plan.showInProfile")}
            </button>
          )}
        </div>
      )}
    </section>
  );
}
