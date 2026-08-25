import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { SettingsPagePrototype } from "./SettingsPagePrototype";
import "./settings-page-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <SettingsPagePrototype />
  </StrictMode>,
);
