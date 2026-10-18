import { useI18n } from "../../i18n";
import {
  STAGED_EVIDENCE_HEADROOM_MIB,
  type ApplicationSettingsView,
} from "../../applicationSettings";

/**
 * States the metrics budget Runs use when it is not the one the view shows
 * (ADR-0183): a document saved before Staged evidence had to keep its
 * headroom beside one Run's budget keeps both values, and Runs use the pool
 * less that headroom until either is changed. The budget may be stored or
 * the default. Nothing when the shown budget is in effect.
 */
export function RunMetricsBudgetInEffect({
  workerJobs,
}: {
  workerJobs: ApplicationSettingsView["workerJobs"];
}) {
  const { formats, t } = useI18n();
  const inEffect = workerJobs.runMetricsMibInEffect;
  if (inEffect === null) return null;
  const budget = workerJobs.runMetricsMib.value;
  return (
    <p
      className="settings-row__note settings-editor__notice"
      role="status"
      data-run-metrics-in-effect
    >
      {t("settings.workerJobs.runMetricsMibInEffect", {
        inEffect: formats.number(inEffect),
        budget: formats.number(budget),
        staged: formats.number(workerJobs.stagedEvidenceMib.value),
        headroom: formats.number(STAGED_EVIDENCE_HEADROOM_MIB),
        needed: formats.number(budget + STAGED_EVIDENCE_HEADROOM_MIB),
      })}
    </p>
  );
}
