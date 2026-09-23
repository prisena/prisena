import { StrictMode, type ReactNode } from "react";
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
  isNativeRealm,
  nativeCapabilityDirectoryDependencies,
  validateFormatFrontendRegistry,
  windowVisibility,
  type FormatCapabilityStore,
} from "./formats/frontend";
import { I18nProvider } from "./i18n";
import { ThemeProvider } from "./theme";
import { followPluginDefaults } from "./formats/frontend/pluginDefaults";

export interface PrisenaBootstrapDependencies {
  /** Test seam. Production validates the eight bundled modules against the generated catalog. */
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
  const store = (dependencies.createStore ?? createRealmFormatCapabilityStore)();
  const stopDefaults = followPluginDefaults(store);
  bindNativeFormatCapabilities(() => store.getSnapshot().capabilities);
  const currentEditorWindowId = dependencies.currentEditorWindowId ?? editorWindowId;
  mount(
    <StrictMode>
      <I18nProvider locale="en">
        <FormatFrontendProvider store={store}>
          <ThemeProvider>
            <ReadyApplication currentEditorWindowId={currentEditorWindowId} />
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
  return createFormatCapabilityStore({
    listen: mock.listen,
    read: mock.read,
    retry: mock.retry,
    onVisible: windowVisibility,
  });
}

function ReadyApplication({
  currentEditorWindowId,
}: {
  currentEditorWindowId(): string | null;
}) {
  const editorId = currentEditorWindowId();
  return editorId ? <EditorWindowApp id={editorId} /> : <App />;
}

function mountRoot(content: ReactNode): void {
  const root = document.getElementById("root");
  if (root === null) throw new Error("Prisena root element is missing");
  createRoot(root).render(content);
}
