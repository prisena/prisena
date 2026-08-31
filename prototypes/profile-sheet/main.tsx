import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@vscode/codicons/dist/codicon.css";
import "../data-format-icons/data-format-icons-prototype.css";
import "../product-document-icons/product-document-icons-prototype.css";
import { ProfileSheetPrototype } from "./ProfileSheet";
import "./profile-sheet-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ProfileSheetPrototype />
  </StrictMode>,
);
