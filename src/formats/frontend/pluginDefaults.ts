import { connectApplicationSettingsChanges, readApplicationSettings, type ApplicationSettingsView } from "../../applicationSettings";
import type { FormatCapabilityStore } from "./store";

/** Preferences affect new-operation presentation; Session producer scopes win. */
export function followPluginDefaults(store: FormatCapabilityStore): () => void {
  let active = true;
  let revision = -1;
  let unlisten: (() => void) | undefined;
  store.setDefaultPlugins({ parquet: null });
  const apply = (view: ApplicationSettingsView) => {
    if (!active || view.documentRevision < revision) return;
    revision = view.documentRevision;
    store.setDefaultPlugins({ parquet: view.pluginDefaults.parquet.value });
  };
  const read = () => { void readApplicationSettings().then(apply).catch(() => undefined); };
  void connectApplicationSettingsChanges(apply).then(dispose => {
    if (!active) { dispose(); return; }
    unlisten = dispose;
    read();
  }).catch(read);
  if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
    window.addEventListener("focus", read);
  }
  return () => {
    active = false;
    unlisten?.();
    if (typeof window !== "undefined" && typeof window.removeEventListener === "function") {
      window.removeEventListener("focus", read);
    }
  };
}
