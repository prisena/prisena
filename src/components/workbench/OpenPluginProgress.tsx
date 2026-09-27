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
  const module = capabilities.providerModule(producer.workerGroupId);
  if (module === null || module.descriptor.pluginId !== producer.pluginId
    || (props.tab.target.targetKind !== null && module.descriptor.targetKind !== props.tab.target.targetKind)) {
    throw new Error("The Open producer does not match its compiled frontend");
  }
  return <OpenAttemptProgress {...props} StatusContent={module.pluginContributions.open.renderLoading} />;
}
