import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@vscode/codicons/dist/codicon.css";
import "../data-format-icons/data-format-icons-prototype.css";
import "../storage-semantic-glyphs/storage-semantic-glyphs-prototype.css";
import { ConceptBoardPrototype } from "./ConceptBoard";
import "./concept-board-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ConceptBoardPrototype />
  </StrictMode>,
);
