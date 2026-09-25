import type { ComponentProps } from "react";
import {
  DeferredPresentation,
  deferredPresentationModule,
} from "../primitives/deferredPresentation";
import type { PlanPane } from "./PlanPane";

/** The Plan canvas, Profile and compare views load after the first paint. */
// A test-only build can fail this import once. Ordinary bundles omit the flag,
// and Vite removes the branch before shipping the selected frontend assets.
let failFirstInjectedLoad = import.meta.env.VITE_PRISENA_TEST_FAIL_PLAN_ONCE === "1";
const planPaneModule = /* @__PURE__ */ deferredPresentationModule(() => {
  if (failFirstInjectedLoad) {
    failFirstInjectedLoad = false;
    return Promise.reject(new Error("injected plan view load failure"));
  }
  return import("./PlanPane");
});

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
