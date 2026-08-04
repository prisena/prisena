import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "../../App";
import { I18nProvider } from "../../i18n";
import { ThemeProvider } from "../../theme";
import "../../styles.css";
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
