import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { ThemeChromePrototype } from "./ThemeChromePrototype";
import "./theme-chrome-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ThemeChromePrototype />
  </StrictMode>,
);
