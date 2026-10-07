import { expect, test } from "bun:test";
import { act } from "react";
import { I18nProvider } from "../src/i18n";
import { ThemeProvider, useTheme } from "../src/theme";
import { SettingsWindow } from "../src/components/settings/SettingsWindow";
import { DEFAULT_SETTINGS_VIEW } from "../src/applicationSettings";
import { followEvidenceWindowSetting } from "../src/evidenceWindow";
import { followPluginDefaults } from "../src/formats/frontend/pluginDefaults";
import { FormatFrontendProvider, useFormatCapabilityRealm } from "../src/formats/frontend";
import { mountReactDom } from "./reactDomFixture";
import { directoryWire } from "./formatCapabilityFixtures";

const settingsEvent = "prisena://application-settings/changed";
const directoryEvent = "format-capability-directory-changed";

// Actual consumers and Tauri adapters; only the final native listen/read ports are fake.
test("realm subscribers do not reinstall settings or directory listeners across Open transitions", async () => {
  const dom = await mountReactDom(null);
  // Bootstrap imports react-dom/client; load it only after the disposable DOM
  // exists so React can detect real input support for subsequent suites.
  const { createRealmFormatCapabilityStore } = await import("../src/bootstrap");
  const log: Array<{ action: string; event: string }> = [];
  const callbacks = new Map<number, (data: unknown) => void>();
  const listeners = new Map<number, { event: string; handler: number }>();
  let callbackId = 0;
  let eventId = 0;
  let revision = 1;
  Reflect.set(window, "__TAURI_INTERNALS__", {
    transformCallback(handler: (data: unknown) => void) { callbacks.set(++callbackId, handler); return callbackId; },
    async invoke(command: string, args: Record<string, unknown> = {}) {
      switch (command) {
        case "plugin:event|listen": {
          if (typeof args.event !== "string" || typeof args.handler !== "number") throw Error("Invalid listen");
          log.push({ action: "listen", event: args.event });
          listeners.set(++eventId, { event: args.event, handler: args.handler }); return eventId;
        }
        case "plugin:event|unlisten": {
          if (typeof args.event !== "string" || typeof args.eventId !== "number") throw Error("Invalid unlisten");
          log.push({ action: "unlisten", event: args.event }); listeners.delete(args.eventId); return;
        }
        case "read_application_settings": return DEFAULT_SETTINGS_VIEW;
        case "read_format_capability_directory": return directoryWire({ revision: String(revision) });
        default: throw Error(`Unexpected native command ${command}`);
      }
    },
  });
  Reflect.set(window, "__TAURI_EVENT_PLUGIN_INTERNALS__", {
    unregisterListener(_event: string, id: number) { const listener = listeners.get(id); if (listener) callbacks.delete(listener.handler); },
  });
  const emit = (event: string, payload: unknown) => {
    for (const [id, listener] of listeners) if (listener.event === event) callbacks.get(listener.handler)?.({ event, id, payload });
  };
  const counts = (event: string) => ({ listen: log.filter(e => e.event === event && e.action === "listen").length,
    unlisten: log.filter(e => e.event === event && e.action === "unlisten").length });
  const store = createRealmFormatCapabilityStore();
  const stopEvidence = followEvidenceWindowSetting();
  const stopDefaults = followPluginDefaults(store);
  function Probe({ opened }: { opened: boolean }) {
    const state = useFormatCapabilityRealm(); const theme = useTheme();
    return <output>{opened ? "opened" : "cold"} {state.phase} {theme.resolvedMode}</output>;
  }
  function Realm({ opened, settings = false }: { opened: boolean; settings?: boolean }) {
    return <I18nProvider><FormatFrontendProvider store={store}><ThemeProvider>
      <Probe opened={opened} />{settings && <SettingsWindow onClose={() => {}} />}
    </ThemeProvider></FormatFrontendProvider></I18nProvider>;
  }
  try {
    await dom.update(<Realm opened={false} />);
    await act(async () => { await store.start(); });
    expect(counts(directoryEvent)).toEqual({ listen: 1, unlisten: 0 });
    expect(counts(settingsEvent)).toEqual({ listen: 3, unlisten: 0 });
    // Open starts/adopts a Worker and broadcasts newer directory/settings facts.
    await act(async () => {
      for (revision = 2; revision <= 4; revision++) {
        emit(directoryEvent, { streamId: "availability-test", revision: String(revision) });
        emit(settingsEvent, DEFAULT_SETTINGS_VIEW); await store.refresh();
      }
    });
    await dom.update(<Realm opened />);
    expect(counts(directoryEvent)).toEqual({ listen: 1, unlisten: 0 });
    expect(counts(settingsEvent)).toEqual({ listen: 3, unlisten: 0 });
    await dom.update(<Realm opened settings />);
    expect(counts(settingsEvent)).toEqual({ listen: 4, unlisten: 0 });
    await act(async () => { emit(settingsEvent, DEFAULT_SETTINGS_VIEW); });
    await dom.update(<Realm opened settings />);
    expect(counts(settingsEvent)).toEqual({ listen: 4, unlisten: 0 });
    await dom.update(<Realm opened />);
    expect(counts(settingsEvent)).toEqual({ listen: 4, unlisten: 1 });
  } finally {
    stopEvidence(); stopDefaults(); store.stop(); await dom.dispose();
  }
  expect(counts(directoryEvent)).toEqual({ listen: 1, unlisten: 1 });
  expect(counts(settingsEvent)).toEqual({ listen: 4, unlisten: 4 });
});
