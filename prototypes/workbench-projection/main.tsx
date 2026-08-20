import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../../src/styles.css";
import { WorkbenchProjectionPrototype } from "./WorkbenchProjectionPrototype";
import "./workbench-projection-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <WorkbenchProjectionPrototype />
  </StrictMode>,
);
