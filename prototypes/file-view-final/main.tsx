import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import {
  FormatFrontendProvider,
  browserMockCapabilityDirectory,
  createFormatCapabilityStore,
  windowVisibility,
} from "../../src/formats/frontend";
import { I18nProvider } from "../../src/i18n";
import { en } from "../../src/i18n/en";
import { ThemeProvider } from "../../src/theme";
import "@vscode/codicons/dist/codicon.css";
import "../../src/styles.css";
import { FileViewFinalPrototype } from "./FileViewFinalPrototype";
import "../file-view-density/file-view-density-prototype.css";
import "../file-view-tables/file-view-tables-prototype.css";
import "../file-view-color/file-view-color-prototype.css";
import "./file-view-final-prototype.css";

// PROTOTYPE ONLY. The Evidence Tool View's dock slot carries the proposed File
// tool here, so its tab says what it now holds, and the Quick Look is titled
// "Structure overview" (round six): on macOS "Quick Look" is the Finder's
// content preview, which this picture is not, and a bare "Overview" is the
// landing page's own name in the Command Center. The catalog object is
// patched in this page's memory; `src/i18n/en.ts` is untouched.
Object.assign(en as unknown as Record<string, string>, {
  "shell.evidenceView": "File",
  "shell.evidenceHint": "The open file's identity, format, storage and Open account",
  "quickLook.title": "Structure overview",
});

// The Browser Mock's capability directory, as the application's bootstrap
// mounts it: the Status Bar and the block cards read the realm it provides.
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
          <FileViewFinalPrototype />
        </ThemeProvider>
      </FormatFrontendProvider>
    </I18nProvider>
  </StrictMode>,
);
