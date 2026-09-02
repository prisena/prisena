import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { I18nProvider } from "../../src/i18n";
import { ThemeProvider } from "../../src/theme";
import "@vscode/codicons/dist/codicon.css";
import "../../src/styles.css";
import { AccountGradientPrototype } from "./AccountGradientPrototype";
import "./account-gradient-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <I18nProvider locale="en">
      <ThemeProvider>
        <AccountGradientPrototype />
      </ThemeProvider>
    </I18nProvider>
  </StrictMode>,
);
