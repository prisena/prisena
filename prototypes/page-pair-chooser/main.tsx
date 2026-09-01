import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@vscode/codicons/dist/codicon.css";
import "../data-format-icons/data-format-icons-prototype.css";
import { PagePairChooserPrototype } from "./PagePairChooser";
import "./page-pair-chooser-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <PagePairChooserPrototype />
  </StrictMode>,
);
