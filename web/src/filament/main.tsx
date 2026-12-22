import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { appHref } from "../app-path";
import { startAppearance } from "../appearance";
import favicon from "../brand/favicon.svg";
import { initializeLitSlice } from "../lit-slice/document";
import { FilamentRoot } from "./app";
import { FilamentHost, filamentHost } from "./host";
import "@fontsource-variable/figtree";
import "../tokens.css";
import "../styles.css";
import "./filament.css";

startAppearance();
// Set here, not in index.html, so the dev server can serve it from src/brand.
const icon = document.getElementById("icon");
if (icon instanceof HTMLLinkElement) icon.href = appHref(favicon);

const root = document.getElementById("root");
if (!root) throw new Error("missing root");
initializeLitSlice();
createRoot(root).render(
  <StrictMode>
    <FilamentHost value={filamentHost()}>
      <FilamentRoot />
    </FilamentHost>
  </StrictMode>,
);
