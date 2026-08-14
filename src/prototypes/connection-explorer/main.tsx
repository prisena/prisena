import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { ConnectionExplorerPrototype } from "./ConnectionExplorerPrototype";
import "./connection-explorer-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ConnectionExplorerPrototype />
  </StrictMode>,
);
