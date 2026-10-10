import { expect, test } from "bun:test";
import { I18nProvider } from "../src/i18n";
import { DEFAULT_SETTINGS_VIEW } from "../src/applicationSettings";
import { HighRefreshRateStatus } from "../src/components/settings/HighRefreshRateStatus";
import { buttonNamed, mountReactDom } from "./reactDomFixture";

for (const state of ["pending", "applied", "restartRequired", "unavailable", "failed"] as const) {
  test(`saved high refresh intent remains distinct from the ${state} policy check`, async () => {
    const appearance = { ...DEFAULT_SETTINGS_VIEW.appearance, highRefreshRate: { value: true, modified: true, default: false },
      highRefreshRateApplication: state };
    const dom = await mountReactDom(<I18nProvider><HighRefreshRateStatus appearance={appearance} onRefresh={async () => {}} /></I18nProvider>);
    try {
      expect(dom.container.textContent).toContain("Saved preference: Prefer high refresh rate");
      expect(dom.container.querySelector('[role="status"]')?.textContent).toContain(state === "restartRequired" ? "Restart Prisena" : `Latest policy check: ${state}`);
      expect(dom.container.textContent).not.toContain("120 FPS");
      if (state === "unavailable" || state === "failed") expect(dom.container.textContent).toContain("saved preference is retained");
      if (state === "restartRequired") {
        await dom.click(buttonNamed(dom.container, "Refresh high refresh rate status"));
        expect(dom.container.textContent).toContain("Current and newly opened windows keep this launch's setting");
      }
    } finally { await dom.dispose(); }
  });
}

test("Refresh failure preserves saved preference and a new committed view clears the stale error", async () => {
  const dom = await mountReactDom(<I18nProvider><HighRefreshRateStatus appearance={DEFAULT_SETTINGS_VIEW.appearance}
    onRefresh={async () => { throw Error("read unavailable"); }} /></I18nProvider>);
  try {
    await dom.click(buttonNamed(dom.container, "Refresh high refresh rate status"));
    expect(dom.container.textContent).toContain("saved preference is unchanged");
    expect(dom.container.textContent).toContain("Saved preference: Follow the system default");
    await dom.update(<I18nProvider><HighRefreshRateStatus appearance={{ ...DEFAULT_SETTINGS_VIEW.appearance }}
      onRefresh={async () => {}} /></I18nProvider>);
    expect(dom.container.textContent).not.toContain("Could not refresh");
    expect(dom.container.textContent).toContain("Latest policy check: unavailable");
    await dom.update(<I18nProvider><HighRefreshRateStatus appearance={{ ...DEFAULT_SETTINGS_VIEW.appearance,
      highRefreshRate: { value: true, default: false, modified: true }, highRefreshRateApplication: "applied" }}
      onRefresh={async () => {}} /></I18nProvider>);
    expect(dom.container.textContent).not.toContain("Could not refresh");
    expect(dom.container.textContent).toContain("Latest policy check: applied");
  } finally { await dom.dispose(); }
});
