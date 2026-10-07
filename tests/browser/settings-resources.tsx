// Full Settings presentation with illustrative ACKs. No native integration.
import { createRoot } from "react-dom/client";
import { I18nProvider } from "../../src/i18n";
import { SettingsWindow } from "../../src/components/settings/SettingsWindow";
import { FormatFrontendProvider, createCompleteFormatFrontendsForTest, createFixedFormatCapabilityStore } from "../../src/formats/frontend";
import { resourceSettings } from "../settingsResourceFixtures";
import "../../src/styles.css";

const params = new URLSearchParams(location.search);
const mode = params.get("theme");
const theme = mode === "light" || mode === "dark" ? mode : matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
document.documentElement.dataset.theme = theme;
document.documentElement.style.colorScheme = theme;
const scenario = params.get("scenario") === "noWorker" ? "noWorker" : "ready";
let sequence = 40;
Object.defineProperty(window, "__TAURI_INTERNALS__", { configurable: true, value: {
  async invoke(command: string) {
    if (command === "read_application_settings") return resourceSettings(scenario, ++sequence);
    if (command === "read_engine_options") return [];
    if (command === "plugin:event|listen") return 1;
    if (command === "plugin:event|unlisten") return;
    throw Error(`Unexpected presentation fixture command: ${command}`);
  }, transformCallback: () => 1, unregisterCallback: () => {},
} });
Object.defineProperty(window, "__TAURI_EVENT_PLUGIN_INTERNALS__", { configurable: true, value: { unregisterListener: () => {} } });
const store = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());
createRoot(document.querySelector("#fixture")!).render(<I18nProvider><FormatFrontendProvider store={store}><SettingsWindow onClose={() => {}} /></FormatFrontendProvider></I18nProvider>);
requestAnimationFrame(() => requestAnimationFrame(() => {
  const category = [...document.querySelectorAll<HTMLButtonElement>(".settings-toc button")].find(button => button.textContent?.startsWith("Opening & Resources"));
  category?.click();
}));
