import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { PlanMapSeamPrototype } from "./PlanMapSeamPrototype";
import "./plan-map-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <PlanMapSeamPrototype />
  </StrictMode>,
);
