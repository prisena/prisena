import type { ComponentProps } from "react";
import {
  DeferredPresentation,
  deferredPresentationModule,
} from "../primitives/deferredPresentation";
import type { MetricProfileView } from "./MetricProfileView";

/** A Run page's Profile reading loads after the first paint, as the Plan view does. */
const metricProfileModule = /* @__PURE__ */ deferredPresentationModule(() => import("./MetricProfileView"));

export function DeferredMetricProfileView(props: ComponentProps<typeof MetricProfileView>) {
  return (
    <DeferredPresentation
      module={metricProfileModule}
      pendingLabel="deferred.profileView"
      render={({ MetricProfileView: LoadedMetricProfileView }) => <LoadedMetricProfileView {...props} />}
    />
  );
}

export function preloadMetricProfileView(): Promise<void> {
  return metricProfileModule.preload();
}
