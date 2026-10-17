import { BUILD_GENERATOR, BUILD_QUERY } from "../../buildSelection";
import { preloadGenerationTabPage } from "../generator/DeferredGenerationTabPage";
import { preloadPlanPane } from "../plan/DeferredPlanPane";
import { preloadMetricProfileView } from "../plan/DeferredMetricProfileView";

/**
 * Fetches the selected deferred views once the Workbench has painted, and
 * before a moved Tab connects to an Editor Window. It never rejects: a load
 * failure surfaces only when that view renders, inside its own boundary.
 */
export function preloadDeferredPresentations(): Promise<void> {
  return Promise.all([
    BUILD_QUERY ? preloadPlanPane() : undefined,
    BUILD_QUERY ? preloadMetricProfileView() : undefined,
    BUILD_GENERATOR ? preloadGenerationTabPage() : undefined,
  ]).then(() => undefined);
}
