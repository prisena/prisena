import {
  connectApplicationSettingsChanges,
  readApplicationSettings,
  readLocalPluginDefault,
  type ApplicationSettingsView,
} from "../../applicationSettings";
import type { FormatCapabilityStore } from "./store";

interface PluginDefaultSources {
  readSettings: typeof readApplicationSettings;
  readLocal: typeof readLocalPluginDefault;
  connect: typeof connectApplicationSettingsChanges;
}

/** Preferences affect new-operation presentation; Session producer scopes win. */
export function followPluginDefaults(
  store: FormatCapabilityStore,
  sources: PluginDefaultSources = {
    readSettings: readApplicationSettings,
    readLocal: readLocalPluginDefault,
    connect: connectApplicationSettingsChanges,
  },
): () => void {
  let active = true;
  let revision = -1;
  let unlisten: (() => void) | undefined;
  store.setDefaultPlugins({ parquet: null });
  const applySelection = (documentRevision: number, pluginId: string) => {
    if (!active || documentRevision < revision) return;
    revision = documentRevision;
    store.setDefaultPlugins({ parquet: pluginId });
  };
  const apply = (view: ApplicationSettingsView) =>
    applySelection(view.documentRevision, view.pluginDefaults.parquet.value);
  const read = () => {
    void sources.readSettings().then(apply).catch(() => {
      void sources.readLocal().then((view) =>
        applySelection(view.documentRevision, view.pluginId)).catch(() => undefined);
    });
  };
  void sources.connect(apply).then(dispose => {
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
