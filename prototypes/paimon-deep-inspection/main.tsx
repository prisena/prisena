import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { I18nProvider } from "../../src/i18n";
import { ThemeProvider } from "../../src/theme";
import "@vscode/codicons/dist/codicon.css";
import "../../src/styles.css";
import { PaimonDeepInspectionPrototype } from "./PaimonDeepInspectionPrototype";
import "./paimon-deep-inspection-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <I18nProvider locale="en">
      <ThemeProvider>
        <PaimonDeepInspectionPrototype />
      </ThemeProvider>
    </I18nProvider>
  </StrictMode>,
);
