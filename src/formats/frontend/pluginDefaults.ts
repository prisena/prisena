import { BUILT_FORMAT_IDS } from "../../buildSelection";
import {
  connectApplicationSettingsChanges,
  readApplicationSettings,
  readLocalPluginDefault,
  type ApplicationSettingsView,
} from "../../applicationSettings";
import type { PluginDefaults } from "./registry";
import type { FormatCapabilityStore } from "./store";

interface PluginDefaultSources {
  readSettings: typeof readApplicationSettings;
  readLocal: typeof readLocalPluginDefault;
  connect: typeof connectApplicationSettingsChanges;
}

/** Every built format is unresolved until the Settings owner answers. */
function unresolvedDefaults(): PluginDefaults {
  return Object.freeze(Object.fromEntries(BUILT_FORMAT_IDS.map((formatId) => [formatId, null])));
}

/** The whole-plugin default of every format the Settings document persists. */
export function pluginDefaultsFromSettings(view: ApplicationSettingsView): PluginDefaults {
  return Object.freeze(Object.fromEntries(
    Object.entries(view.pluginDefaults).map(([formatId, projection]) => [formatId, projection.value]),
  ));
}

/** Preferences affect new-operation presentation; Session producer scopes win. */
export function followPluginDefaults(
  store: Pick<FormatCapabilityStore, "setDefaultPlugins">,
  sources: PluginDefaultSources = {
    readSettings: readApplicationSettings,
    readLocal: readLocalPluginDefault,
    connect: connectApplicationSettingsChanges,
  },
): () => void {
  let active = true;
  let revision = -1;
  let unlisten: (() => void) | undefined;
  store.setDefaultPlugins(unresolvedDefaults());
  const applySelection = (documentRevision: number, defaults: PluginDefaults) => {
    if (!active || documentRevision < revision) return;
    revision = documentRevision;
    store.setDefaultPlugins({ ...unresolvedDefaults(), ...defaults });
  };
  const apply = (view: ApplicationSettingsView) =>
    applySelection(view.documentRevision, pluginDefaultsFromSettings(view));
  const read = () => {
    void sources.readSettings().then(apply).catch(() => {
      void sources.readLocal().then((view) =>
        applySelection(view.documentRevision, view.pluginDefaults)).catch(() => undefined);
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
