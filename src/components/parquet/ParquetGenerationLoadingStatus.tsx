import { useI18n } from "../../i18n";
import type { GenerationSnapshot } from "../../types";
import { Spinner } from "../primitives/Spinner";

/** Only the accepted writer's observed phase and counters appear here. */
export function ParquetGenerationLoadingStatus({ snapshot }: { snapshot: GenerationSnapshot }) {
  const { t, formats } = useI18n();
  const phase = snapshot.phase === "canceling" ? "generator.cancelingDetail"
    : snapshot.phase === "preparing" ? "generator.preparingDetail"
      : snapshot.phase === "finalizing" ? "generator.finalizingDetail" : "generator.runningDetail";
  return <div className="parquet-generation-loading" role="status">
    <Spinner />
    <div>
      <strong>{t("generator.parquetWriter")}</strong>
      <p>{t(phase)}</p>
      {snapshot.currentTable && <p>{t("generator.currentOutput")}: {snapshot.currentTable}</p>}
      <p>{t("generator.finishedCount", {
        completed: formats.number(snapshot.completedOutputs),
        total: formats.number(snapshot.totalOutputs),
      })} · {t("generator.rowsWritten")}: {formats.number(snapshot.rowsWritten)}</p>
    </div>
  </div>;
}
