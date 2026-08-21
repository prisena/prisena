import { useI18n } from "../../i18n";
import type { PlanArtifact } from "../../types";
import { VirtualLines, type ViewportHeight } from "../table/VirtualTable";
import { PlanEvidenceBadge } from "./PlanEvidenceBadge";
import { cx } from "../../shared/classNames";

export function PlanRawView({
  artifact,
  height,
}: {
  artifact: PlanArtifact;
  height: ViewportHeight;
}) {
  const { formats, t } = useI18n();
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
      </div>
      <VirtualLines
        text={artifact.raw.text}
        height={height}
        ariaLabel={t("plan.rawViewportAria", { phase: artifact.phase.nativeName })}
      />
    </section>
  );
}
