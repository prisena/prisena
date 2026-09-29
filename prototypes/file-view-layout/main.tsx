import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import {
  FormatFrontendProvider,
  browserMockCapabilityDirectory,
  createFormatCapabilityStore,
  windowVisibility,
} from "../../src/formats/frontend";
import { I18nProvider } from "../../src/i18n";
import { ThemeProvider } from "../../src/theme";
import "@vscode/codicons/dist/codicon.css";
import "../../src/styles.css";
import { FileViewLayoutPrototype } from "./FileViewLayoutPrototype";
import "./file-view-layout-prototype.css";

// The Browser Mock's capability directory, as the application's own bootstrap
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
          <FileViewLayoutPrototype />
        </ThemeProvider>
      </FormatFrontendProvider>
    </I18nProvider>
  </StrictMode>,
);
