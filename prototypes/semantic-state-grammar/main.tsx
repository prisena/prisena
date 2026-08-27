import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@vscode/codicons/dist/codicon.css";
import { SemanticStateGrammarPrototype } from "./SemanticStateGrammarPrototype";
import "./semantic-state-grammar-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <SemanticStateGrammarPrototype />
  </StrictMode>,
);
