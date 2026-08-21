import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { IconGlassPrototype } from "./IconGlassPrototype";
import "./icon-glass-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <IconGlassPrototype />
  </StrictMode>,
);
