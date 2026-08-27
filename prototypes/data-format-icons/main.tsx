import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@vscode/codicons/dist/codicon.css";
import { DataFormatIconsPrototype } from "./DataFormatIconsPrototype";
import "./data-format-icons-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <DataFormatIconsPrototype />
  </StrictMode>,
);
