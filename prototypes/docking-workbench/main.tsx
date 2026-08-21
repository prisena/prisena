import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@vscode/codicons/dist/codicon.css";
import { DockingWorkbenchPrototype } from "./DockingWorkbenchPrototype";
import "./docking-workbench-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <DockingWorkbenchPrototype />
  </StrictMode>,
);
