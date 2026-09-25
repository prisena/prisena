import type { ComponentProps } from "react";
import {
  DeferredPresentation,
  deferredPresentationModule,
} from "../primitives/deferredPresentation";
import type { PlanPane } from "./PlanPane";

/** The Plan canvas, Profile and compare views load after the first paint. */
const planPaneModule = /* @__PURE__ */ deferredPresentationModule(() => import("./PlanPane"));

export function DeferredPlanPane(props: ComponentProps<typeof PlanPane>) {
  return (
    <DeferredPresentation
      module={planPaneModule}
      pendingLabel="deferred.planView"
      render={({ PlanPane: LoadedPlanPane }) => <LoadedPlanPane {...props} />}
    />
  );
}

export function preloadPlanPane(): Promise<void> {
  return planPaneModule.preload();
}
