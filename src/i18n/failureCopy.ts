import { SELECTED_PLUGIN_MANIFESTS } from "../buildSelection";
import { isMessageKey, type MessageKey } from "./index";

export function failureMessageKey(code: string, pluginId?: string, subject?: string | null): MessageKey | undefined {
  if (code === "unsupportedSource") {
    if (subject === "erasure-coded") return "failure.shared.hdfsErasureCoded";
    if (subject === "encryption-zone") return "failure.shared.hdfsEncryptionZone";
  }
  const producer = pluginId
    ?? (SELECTED_PLUGIN_MANIFESTS.length === 1 ? SELECTED_PLUGIN_MANIFESTS[0]?.id : undefined);
  if (producer !== undefined) {
    const own = "failure." + producer + "." + code;
    if (isMessageKey(own)) return own;
  }
  const shared = "failure.shared." + code;
  return isMessageKey(shared) ? shared : undefined;
}
