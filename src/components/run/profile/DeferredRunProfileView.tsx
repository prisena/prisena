import type { ComponentProps } from "react";
import {
  DeferredPresentation,
  deferredPresentationModule,
} from "../../primitives/deferredPresentation";
import type { RunProfileView } from "./RunProfileView";

/** A Run page's Profile loads after the first paint, as the Plan view does. */
const runProfileModule = /* @__PURE__ */ deferredPresentationModule(() => import("./RunProfileView"));

export function DeferredRunProfileView(props: ComponentProps<typeof RunProfileView>) {
  return (
    <DeferredPresentation
      module={runProfileModule}
      pendingLabel="deferred.profileView"
      render={({ RunProfileView: LoadedRunProfileView }) => <LoadedRunProfileView {...props} />}
    />
  );
}

export function preloadRunProfileView(): Promise<void> {
  return runProfileModule.preload();
}
