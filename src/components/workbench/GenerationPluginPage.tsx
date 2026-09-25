import type { GeneratorController } from "../../generator/useGenerator";
import { GENERATION_TARGET_KINDS } from "../../generator/generationModel";
import type { GenerationTabBinding } from "../../types";
import { useFormatCapabilities } from "../../formats/frontend";
import { DeferredGenerationTabPage } from "../generator/DeferredGenerationTabPage";

/** Mount the accepted writer's frontend without consulting the current default. */
export function GenerationPluginPage({
  tab,
  controller,
  rootSelectionInFlight,
}: {
  tab: GenerationTabBinding;
  controller: GeneratorController;
  rootSelectionInFlight: boolean;
}) {
  const capabilities = useFormatCapabilities();
  const binding = tab.snapshot.plugin;
  if (!binding) {
    return <DeferredGenerationTabPage tab={tab} controller={controller}
      rootSelectionInFlight={rootSelectionInFlight} />;
  }
  const format = tab.snapshot.formats[0];
  if (!format) throw new Error("The accepted generation has no format");
  const frontend = capabilities.forProvider({ workerGroupId: binding.workerGroupId })
    .frontendModule(GENERATION_TARGET_KINDS[format]);
  if (frontend.descriptor.pluginId !== binding.pluginId) {
    throw new Error("The generation producer does not match its compiled frontend");
  }
  const Render = frontend.pluginContributions?.generate?.render;
  if (!Render) throw new Error("The generation producer has no Generate page");
  const LoadingContent = frontend.pluginContributions?.generate?.renderLoading;
  if (!LoadingContent) throw new Error("The generation producer has no loading renderer");
  return <Render tab={tab} controller={controller} rootSelectionInFlight={rootSelectionInFlight}
    LoadingContent={LoadingContent} />;
}
