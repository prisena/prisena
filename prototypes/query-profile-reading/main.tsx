// PROTOTYPE / THROWAWAY (issue #655). Mounts the Profile reading prototype;
// build.ts bundles it into one self-contained page.
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";

const root = document.getElementById("root");
if (root) createRoot(root).render(<StrictMode><App /></StrictMode>);
