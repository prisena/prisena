// PROTOTYPE / THROWAWAY (issue #651). Mounts the Query work surface
// prototype with the application's own providers over the Browser Mock.
import { StrictMode, Suspense } from "react";
import { createRoot } from "react-dom/client";
import {
  FormatFrontendProvider,
  browserMockCapabilityDirectory,
  createFormatCapabilityStore,
  windowVisibility,
} from "../../src/formats/frontend";
import { I18nProvider, messages } from "../../src/i18n";
import { ThemeProvider } from "../../src/theme";
import { ContextMenuProvider } from "../../src/components/overlays/ContextMenu";
import "@vscode/codicons/dist/codicon.css";
import "../../src/styles.css";
import "./query-work-surface-prototype.css";
import { QueryWorkSurfacePrototype } from "./QueryWorkSurfacePrototype";

// PROTOTYPE ONLY. Variant C borrows three dock slots for its Results, Plan
// and Profile Tools, so their Tabs say what they hold. The catalog is
// patched in this page's memory (the merged `messages` the provider reads);
// `src/i18n/en.ts` is untouched.
Object.assign(messages as unknown as Record<string, string>, {
  "shell.runResultView": "Results",
  "shell.runResultHint": "The shown Run's rows (variant C)",
  "shell.physicalEntriesView": "Plan",
  "shell.physicalEntriesHint": "The shown Run's plan phases (variant C)",
  "shell.selectedBytesView": "Profile",
  "shell.selectedBytesHint": "The shown Run's metrics by operator (variant C)",
});

const mock = browserMockCapabilityDirectory();
const store = createFormatCapabilityStore({
  listen: mock.listen,
  read: mock.read,
  retry: mock.retry,
  onVisible: windowVisibility,
});
void store.start();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <I18nProvider locale="en">
      <FormatFrontendProvider store={store}>
        <ThemeProvider>
          <ContextMenuProvider>
            <Suspense fallback={<div className="qws-notice" role="status">Loading the recorded Run…</div>}>
              <QueryWorkSurfacePrototype />
            </Suspense>
          </ContextMenuProvider>
        </ThemeProvider>
      </FormatFrontendProvider>
    </I18nProvider>
  </StrictMode>,
);
