import { SELECTED_PLUGIN_MANIFESTS } from "../../buildSelection";
import {
  PLUGIN_CAPABILITY_NAMES,
  formatFunctionCapability,
  useFormatCapabilities,
  type PluginCapabilityName,
} from "../../formats/frontend";
import { useI18n, type MessageKey } from "../../i18n";
import { formatCallabilityMessageKey } from "../workbench/workerAvailabilityCopy";

const labels: Readonly<Record<PluginCapabilityName, MessageKey>> = {
  open: "plugins.open", metadataPreview: "plugins.metadataPreview", dataPreview: "plugins.dataPreview",
  query: "plugins.query", generate: "plugins.generate",
};

/** Every selected plugin of one format, with what its compiled frontend provides now. */
export function PluginCapabilityMatrix({ formatId, selected }: { formatId: string; selected: string }) {
  const { t } = useI18n();
  const capabilities = useFormatCapabilities();
  const plugins = SELECTED_PLUGIN_MANIFESTS.filter(plugin => plugin.formatId === formatId);
  return <div className="plugin-capability-matrix" tabIndex={0} role="region" aria-label={t("settings.plugins.matrix")}>
    {!plugins.some(plugin => plugin.id === selected) && <p role="status">{t("plugins.defaultMissing")}</p>}
    <table>
      <caption>{t("settings.plugins.matrix")}</caption>
      <thead><tr><th scope="col">{t("plugins.plugin")}</th>{PLUGIN_CAPABILITY_NAMES.map(name => <th scope="col" key={name}>{t(labels[name])}</th>)}</tr></thead>
      <tbody>{plugins.map(plugin => {
        const scoped = capabilities.forProvider({ workerGroupId: plugin.providerId });
        const module = capabilities.providerModule(plugin.providerId);
        const provided = module?.descriptor.capabilities ?? [];
        return <tr key={plugin.id} aria-current={selected === plugin.id ? "true" : undefined}>
          <th scope="row">{plugin.id}</th>
          {PLUGIN_CAPABILITY_NAMES.map(name => {
            const declared = provided.includes(name);
            const unavailable = declared && module ? module.descriptor.functionIds
              .filter(id => formatFunctionCapability(id) === name && !id.endsWith(".recognize"))
              .map(id => scoped.capability(id).callability)
              .find(callability => callability.state !== "requestable") : undefined;
            const available = declared && unavailable === undefined;
            const message = !declared ? t("plugins.capabilityMissing")
              : unavailable ? t(formatCallabilityMessageKey(unavailable)) : t("plugins.available");
            return <td key={name} className={declared ? undefined : "is-unavailable"} title={message} aria-label={`${t(labels[name])}: ${message}`}>
              {t(!declared ? "plugins.notProvided" : available ? "plugins.available" : "plugins.unavailable")}
            </td>;
          })}
        </tr>;
      })}</tbody>
    </table>
  </div>;
}
