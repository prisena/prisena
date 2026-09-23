import { useFormatCapabilities } from "../../formats/frontend";
import type { OpeningTabBinding } from "../../types";
import { OpenAttemptProgress } from "./OpenAttemptProgress";

/** A selected Open keeps its producer even if the format default changes. */
export function OpenPluginProgress(props: {
  tab: OpeningTabBinding;
  onCancel(): void;
  onClose(): void;
  onRetry(): void;
}) {
  const capabilities = useFormatCapabilities();
  const producer = props.tab.attempt?.snapshot?.plugin;
  if (!producer) return <OpenAttemptProgress {...props} />;
  const module = capabilities.forProvider({ workerGroupId: producer.workerGroupId })
    .frontendModule("parquetFile");
  if (module.descriptor.pluginId !== producer.pluginId) {
    throw new Error("The Open producer does not match its compiled frontend");
  }
  const StatusContent = module.pluginContributions?.open.renderLoading;
  if (!StatusContent) throw new Error("The Open producer has no loading renderer");
  return <OpenAttemptProgress {...props} StatusContent={StatusContent} />;
}
