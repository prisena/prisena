import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "../../src/App";
import { I18nProvider } from "../../src/i18n";
import { ThemeProvider } from "../../src/theme";
import "../../src/styles.css";
import { SidebarWorkbenchPrototype } from "./SidebarWorkbenchPrototype";
import "./sidebar-workbench-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <I18nProvider locale="en">
      <ThemeProvider>
        <SidebarWorkbenchPrototype app={<App />} />
      </ThemeProvider>
    </I18nProvider>
  </StrictMode>,
);
