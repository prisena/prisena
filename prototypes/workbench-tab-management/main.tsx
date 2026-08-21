import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../../src/styles.css";
import { TabManagementPrototype } from "./TabManagementPrototype";
import "./workbench-tab-management-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <TabManagementPrototype />
  </StrictMode>,
);
