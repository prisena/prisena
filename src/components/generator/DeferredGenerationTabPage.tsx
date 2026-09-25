import {
  DeferredPresentation,
  deferredPresentationModule,
} from "../primitives/deferredPresentation";
import type { GenerationTabPageProps } from "./GenerationTabPage";

/** The Generate Tab page loads after the first paint; its admission does not. */
const generationTabPageModule = /* @__PURE__ */ deferredPresentationModule(
  () => import("./GenerationTabPage"),
);

export function DeferredGenerationTabPage(props: GenerationTabPageProps) {
  return (
    <DeferredPresentation
      module={generationTabPageModule}
      pendingLabel="deferred.generationView"
      render={({ GenerationTabPage }) => <GenerationTabPage {...props} />}
    />
  );
}

export function preloadGenerationTabPage(): Promise<void> {
  return generationTabPageModule.preload();
}
