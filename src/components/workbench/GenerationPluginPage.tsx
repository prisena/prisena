import type { GeneratorController } from "../../generator/useGenerator";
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
  const frontend = capabilities.providerModule(binding.workerGroupId);
  if (frontend === null || frontend.descriptor.formatId !== format
    || frontend.descriptor.pluginId !== binding.pluginId) {
    throw new Error("The generation producer does not match its compiled frontend");
  }
  const generate = frontend.pluginContributions.generate;
  if (!generate) throw new Error("The generation producer has no Generate contribution");
  return <generate.render tab={tab} controller={controller} rootSelectionInFlight={rootSelectionInFlight}
    LoadingContent={generate.renderLoading} />;
}
