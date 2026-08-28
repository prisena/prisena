import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { ProductDocumentIconsPrototype } from "./ProductDocumentIconsPrototype";
import "./product-document-icons-prototype.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ProductDocumentIconsPrototype />
  </StrictMode>,
);
