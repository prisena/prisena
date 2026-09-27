import { useI18n } from "../../i18n";
import type { InspectionPreviewScope, InspectionPreviewState } from "../../types";
import { Spinner } from "../primitives/Spinner";
import { ArrowGrid } from "../table/ArrowGrid";
import type { ViewportHeight } from "../table/VirtualTable";

/**
 * The Data Preview contribution of a document plugin. A document presents
 * its rows through `rows` blocks on its own pages, so the fixed Preview Tool
 * holds no window for a document route; this renders one if a host hands it
 * a window anyway, through the one Arrow grid.
 */
export function DocumentPreviewWindow({ state, height }: {
  state: InspectionPreviewState;
  height?: ViewportHeight;
}) {
  const { t } = useI18n();
  if (state.loading) return <DocumentPreviewLoading scope={state.scope} />;
  if (state.error) return <p role="alert" className="document-state is-failed">{state.error}</p>;
  const data = state.data;
  if (!data || data.kind !== "rows") {
    return <p role="status" className="document-state">{t("document.previewUnavailable")}</p>;
  }
  return <ArrowGrid ariaLabel={t("document.rowsAria")} table={data.table} columns={data.columns}
    cellCharacterLimit={data.cellCharacterLimit} rowKey={(row) => data.offset + row} height={height ?? "fill"} />;
}

export function DocumentPreviewLoading({ scope }: { scope: InspectionPreviewScope }) {
  const { t } = useI18n();
  void scope;
  return <p role="status" className="document-state"><Spinner /> {t("document.rowsLoading")}</p>;
}
