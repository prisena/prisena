import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@vscode/codicons/dist/codicon.css";
// The geometry comes from the prototypes that authored it, so their sheets come too.
import "../data-format-icons/data-format-icons-prototype.css";
import "../product-document-icons/product-document-icons-prototype.css";
import { MarkSheetPrototype } from "./MarkSheet";
import "./mark-sheet-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <MarkSheetPrototype />
  </StrictMode>,
);
