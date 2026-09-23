import { COMPLETE_PLUGIN_SOURCE_CATALOG } from "../../../src-tauri/resources/format-plugins/formatPluginStartup.generated";
import { BUILT_PLUGIN_IDS } from "../../buildSelection";
import { useFormatCapabilities } from "../../formats/frontend";
import { PLUGIN_CAPABILITY_NAMES, type PluginCapabilityName } from "../../formats/frontend/pluginCapabilities";
import { PARQUET_CAPABILITY_FUNCTIONS } from "../../formats/frontend/plugins.generated";
import { useI18n, type MessageKey } from "../../i18n";
import { formatCallabilityMessageKey } from "../workbench/workerAvailabilityCopy";

const labels: Record<PluginCapabilityName, MessageKey> = {
  open: "plugins.open", metadataPreview: "plugins.metadataPreview", dataPreview: "plugins.dataPreview",
  query: "plugins.query", generate: "plugins.generate",
};

export function PluginCapabilityMatrix({ selected }: { selected: string }) {
  const { t } = useI18n();
  const capabilities = useFormatCapabilities();
  const plugins = COMPLETE_PLUGIN_SOURCE_CATALOG.filter(plugin => plugin.formatId === "parquet" && BUILT_PLUGIN_IDS.includes(plugin.pluginId));
  return <div className="plugin-capability-matrix" tabIndex={0} role="region" aria-label={t("settings.plugins.matrix")}>
    {!plugins.some(plugin => plugin.pluginId === selected) && <p role="status">{t("plugins.defaultMissing")}</p>}
    <table>
      <caption>{t("settings.plugins.matrix")}</caption>
      <thead><tr><th scope="col">{t("plugins.plugin")}</th>{PLUGIN_CAPABILITY_NAMES.map(name => <th scope="col" key={name}>{t(labels[name])}</th>)}</tr></thead>
      <tbody>{plugins.map(plugin => {
        const scoped = capabilities.forProvider({ workerGroupId: plugin.providerId });
        const provided = scoped.frontendModule("parquetFile").descriptor.capabilities ?? [];
        return <tr key={plugin.pluginId} aria-current={selected === plugin.pluginId ? "true" : undefined}>
          <th scope="row">{plugin.pluginId}</th>
          {PLUGIN_CAPABILITY_NAMES.map(name => {
            const declared = provided.includes(name);
            const unavailable = declared ? PARQUET_CAPABILITY_FUNCTIONS[name]
              .filter(id => !id.endsWith(".recognize"))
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
