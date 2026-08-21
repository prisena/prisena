import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { MatureWorkbenchPrototype } from "./MatureWorkbenchPrototype";
import "./mature-workbench-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <MatureWorkbenchPrototype />
  </StrictMode>,
);

