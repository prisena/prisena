import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { EditorWindowApp } from "./components/workbench/EditorWindowApp";
import { editorWindowId } from "./editorWindows";
import { I18nProvider } from "./i18n";
import { ThemeProvider } from "./theme";
import { followEvidenceWindowSetting } from "./evidenceWindow";
import { FormatFrontendProvider } from "./formats/frontend";
import "@vscode/codicons/dist/codicon.css";
import "./styles.css";

// Started outside React: the readers that ask for a window are request
// builders, not components, so the value has to be in place before the first
// route builds its account request rather than after a provider mounts.
followEvidenceWindowSetting();
const editorId = editorWindowId();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <I18nProvider locale="en">
      <FormatFrontendProvider>
        <ThemeProvider>
          {editorId ? <EditorWindowApp id={editorId} /> : <App />}
        </ThemeProvider>
      </FormatFrontendProvider>
    </I18nProvider>
  </StrictMode>,
);
