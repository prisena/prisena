import type { MessageKey } from "../../i18n";
import type { FormatFunctionCallability } from "../../formats/frontend";

/** One message per Callability state; the Worker row carries the details. */
export function formatCallabilityMessageKey(
  callability: FormatFunctionCallability,
): MessageKey {
  if (callability.state === "unavailable") {
    if (callability.code === "pluginDefaultNotSelected") return "plugins.defaultMissing";
    if (callability.code === "pluginDefaultsUnresolved") return "plugins.defaultLoading";
    if (callability.code === "pluginCapabilityNotProvided") return "plugins.capabilityMissing";
  }
  switch (callability.state) {
    case "syncing": return "workerAvailability.checkingFormatSupport";
    case "requestable": return "workerAvailability.functionRequestable";
    case "unavailable":
      switch (callability.reason) {
        case "workerFailed": return "workerAvailability.functionWorkerFailed";
        case "workerStopping": return "workerAvailability.functionWorkerStopping";
        case "workerRejected": return "workerAvailability.functionWorkerRejected";
        case "rootFailed":
        case "rootRejected": return "workerAvailability.functionRootFailed";
        case "rootStopping": return "workerAvailability.functionRootStopping";
        case "syncFault": return "workerAvailability.functionSyncFault";
        case "notDeclared": return "workerAvailability.functionNotDeclared";
      }
  }
}
