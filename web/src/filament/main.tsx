import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { startAppearance } from "../appearance";
import favicon from "../brand/favicon.svg";
import { FilamentRoot } from "./app";
import { FilamentHost, selfHosted, workshop } from "./host";
import "@fontsource-variable/figtree";
import "../tokens.css";
import "../styles.css";
import "./filament.css";

startAppearance();
// Set here, not in index.html, so the dev server can serve it from src/brand.
const icon = document.getElementById("icon");
if (icon instanceof HTMLLinkElement) icon.href = favicon;

const root = document.getElementById("root");
if (!root) throw new Error("missing root");
createRoot(root).render(
  <StrictMode>
    <FilamentHost value={document.documentElement.dataset.filamentHost === "standalone" ? selfHosted : workshop}>
      <FilamentRoot />
    </FilamentHost>
  </StrictMode>,
);
