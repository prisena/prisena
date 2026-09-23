import { useI18n } from "../../i18n";
import type { InspectionPreviewScope } from "../../types";
import { Spinner } from "../primitives/Spinner";

/** A bounded Parquet read has no row count until its exact window is delivered. */
export function ParquetPreviewLoadingStatus({ scope }: { scope: InspectionPreviewScope }) {
  const { t } = useI18n();
  return <section className="data-inline-preview data-inline-preview--tool parquet-preview-loading"
    data-preview-scope={scope.kind}>
    <div className="data-inline-preview__state" role="status">
      <Spinner /> <span>{t("preview.loading")}</span>
    </div>
  </section>;
}
