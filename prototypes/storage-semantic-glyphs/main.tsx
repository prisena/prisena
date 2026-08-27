import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@vscode/codicons/dist/codicon.css";
import { StorageSemanticGlyphsPrototype } from "./StorageSemanticGlyphsPrototype";
import "./storage-semantic-glyphs-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <StorageSemanticGlyphsPrototype />
  </StrictMode>,
);
