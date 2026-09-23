import type { PluginOpenLoadingPresentation } from "../../formats/frontend/pluginCapabilities";
import { Spinner } from "../primitives/Spinner";

/** The Open-only plugin chooses a compact status inside the shared controls. */
export function ParquetBasicOpenLoadingStatus({ phase, message, state }: PluginOpenLoadingPresentation) {
  return <div className="parquet-basic-open-loading">
    <div className="opening-page__status-heading">
      {state !== "failed" && <span className="opening-page__indicator" aria-hidden="true"><Spinner /></span>}
      <strong>{phase}</strong>
    </div>
    <p className={state === "failed" ? "opening-page__failure" : undefined}>{message}</p>
  </div>;
}
