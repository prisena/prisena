// Full Settings with the in-memory Browser Mock. No native policy acceptance.
import { createRoot } from "react-dom/client";
import { I18nProvider } from "../../src/i18n";
import { SettingsWindow } from "../../src/components/settings/SettingsWindow";
import { FormatFrontendProvider, createCompleteFormatFrontendsForTest, createFixedFormatCapabilityStore } from "../../src/formats/frontend";
import { applyApplicationSettingsMutation, resetBrowserMockSettings } from "../../src/applicationSettings";
import "@vscode/codicons/dist/codicon.css";
import "../../src/styles.css";

const params = new URLSearchParams(location.search);
const preference = params.get("theme");
const theme = preference === "light" || preference === "dark" ? preference : matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
document.documentElement.dataset.theme = theme;
document.documentElement.style.colorScheme = theme;
resetBrowserMockSettings();
if (params.get("enabled") === "1") await applyApplicationSettingsMutation(0, { kind: "setHighRefreshRate", value: true });
const store = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());
createRoot(document.querySelector("#fixture")!).render(<I18nProvider><FormatFrontendProvider store={store}>
  <SettingsWindow onClose={() => {}} />
</FormatFrontendProvider></I18nProvider>);
// The asynchronous settings read can finish after the first two frames.
// Observe just until its navigation arrives, then release both resources.
const fixture = document.querySelector<HTMLElement>("#fixture")!;
const selectAppearance = () => {
  const category = [...fixture.querySelectorAll<HTMLButtonElement>("nav[aria-label] button")]
    .find(button => button.textContent?.trim().startsWith("Appearance"));
  if (!category) return;
  observer.disconnect();
  clearTimeout(deadline);
  category.click();
  fixture.dataset.ready = "appearance";
};
const observer = new MutationObserver(selectAppearance);
const deadline = setTimeout(() => { observer.disconnect(); fixture.dataset.ready = "unavailable"; }, 5_000);
observer.observe(fixture, { childList: true, subtree: true });
selectAppearance();
