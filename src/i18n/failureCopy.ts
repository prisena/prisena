import { SELECTED_PLUGIN_MANIFESTS } from "../buildSelection";
import { isMessageKey, type MessageKey } from "./index";

export function failureMessageKey(code: string, pluginId?: string): MessageKey | undefined {
  const producer = pluginId
    ?? (SELECTED_PLUGIN_MANIFESTS.length === 1 ? SELECTED_PLUGIN_MANIFESTS[0]?.id : undefined);
  if (producer !== undefined) {
    const own = "failure." + producer + "." + code;
    if (isMessageKey(own)) return own;
  }
  const shared = "failure.shared." + code;
  return isMessageKey(shared) ? shared : undefined;
}
