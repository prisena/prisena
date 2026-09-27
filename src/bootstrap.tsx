import { StrictMode, Suspense, use, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { EditorWindowApp } from "./components/workbench/EditorWindowApp";
import { editorWindowId } from "./editorWindows";
import { bindNativeFormatCapabilities } from "./api/nativeInspectorApi";
import {
  FormatFrontendProvider,
  FormatFrontendRegistryFailure,
  browserMockCapabilityDirectory,
  createFormatCapabilityStore,
  followBrowserMockPluginDefaults,
  isNativeRealm,
  nativeCapabilityDirectoryDependencies,
  validateFormatFrontendRegistry,
  windowVisibility,
  type FormatCapabilityStore,
} from "./formats/frontend";
import { I18nProvider } from "./i18n";
import { ThemeProvider } from "./theme";
import { followPluginDefaults } from "./formats/frontend/pluginDefaults";
import { loadBrowserMockPayloads } from "./api/browserMockPayloads";

export interface PrisenaBootstrapDependencies {
  /** Test seam. Production validates the bundled plugins against their manifests. */
  readonly validateRegistry?: () => void;
  /** Test seam. Production subscribes to the native directory or the Browser Mock's. */
  readonly createStore?: () => FormatCapabilityStore;
  readonly mount?: (content: ReactNode) => void;
  readonly currentEditorWindowId?: () => string | null;
}

/**
 * Mount the ordinary Workbench immediately with a syncing capability
 * directory. Only a corrupt compiled registry keeps a full-screen failure:
 * the application cannot map its own routes then. Native package, Worker or
 * directory failures render through the Status Bar while the host stays
 * usable (ADR-0145).
 */
export async function bootstrapPrisena(
  dependencies: PrisenaBootstrapDependencies = {},
): Promise<void> {
  const mount = dependencies.mount ?? mountRoot;
  try {
    (dependencies.validateRegistry ?? validateFormatFrontendRegistry)();
  } catch (error) {
    mount(
      <StrictMode>
        <I18nProvider locale="en">
          <FormatFrontendRegistryFailure error={error} />
        </I18nProvider>
      </StrictMode>,
    );
    return;
  }
  // The Browser Mock replays recorded Worker results. Mounting stays
  // immediate; only its Workbench waits for them, so the seeded Session
  // starts with its Run. A missing fixture leaves the mock without a Run.
  const browserMockPayloads = isNativeRealm()
    ? null
    : loadBrowserMockPayloads().then(() => undefined, () => undefined);
  const store = (dependencies.createStore ?? createRealmFormatCapabilityStore)();
  const stopDefaults = followPluginDefaults(store);
  bindNativeFormatCapabilities(() => store.getSnapshot().capabilities);
  const currentEditorWindowId = dependencies.currentEditorWindowId ?? editorWindowId;
  mount(
    <StrictMode>
      <I18nProvider locale="en">
        <FormatFrontendProvider store={store}>
          <ThemeProvider>
            <ReadyApplication
              currentEditorWindowId={currentEditorWindowId}
              browserMockPayloads={browserMockPayloads}
            />
          </ThemeProvider>
        </FormatFrontendProvider>
      </I18nProvider>
    </StrictMode>,
  );
  if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
    window.addEventListener("beforeunload", () => { stopDefaults(); store.stop(); });
  }
  await store.start();
}

/** One store per realm: native Windows read the application registry, the Browser Mock its fixture. */
export function createRealmFormatCapabilityStore(): FormatCapabilityStore {
  if (isNativeRealm()) {
    return createFormatCapabilityStore({
      ...nativeCapabilityDirectoryDependencies(),
      onVisible: windowVisibility,
    });
  }
  const mock = browserMockCapabilityDirectory();
  if (typeof window !== "undefined") {
    // A console seam for driving Worker states in the Browser Mock; it is not
    // reachable from native realms and drives nothing but the mock fixture.
    (window as Window & { __prisenaBrowserMock?: unknown }).__prisenaBrowserMock = {
      capabilityDirectory: mock,
    };
  }
  const store = createFormatCapabilityStore({
    listen: mock.listen,
    read: mock.read,
    retry: mock.retry,
    onVisible: windowVisibility,
  });
  return {
    ...store,
    setDefaultPlugins(defaults) {
      followBrowserMockPluginDefaults(defaults);
      store.setDefaultPlugins(defaults);
    },
  };
}

function ReadyApplication({
  currentEditorWindowId,
  browserMockPayloads,
}: {
  currentEditorWindowId(): string | null;
  browserMockPayloads: Promise<void> | null;
}) {
  const editorId = currentEditorWindowId();
  if (editorId) return <EditorWindowApp id={editorId} />;
  if (!browserMockPayloads) return <App />;
  return (
    <Suspense fallback={null}>
      <BrowserMockPayloadGate ready={browserMockPayloads}>
        <App />
      </BrowserMockPayloadGate>
    </Suspense>
  );
}

/** Suspends the Browser Mock Workbench until its recorded payloads settle. */
function BrowserMockPayloadGate({ ready, children }: { ready: Promise<void>; children: ReactNode }) {
  use(ready);
  return children;
}

function mountRoot(content: ReactNode): void {
  const root = document.getElementById("root");
  if (root === null) throw new Error("Prisena root element is missing");
  createRoot(root).render(content);
}
