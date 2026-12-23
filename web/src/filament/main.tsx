import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { mountSignIn } from "../../../host/web/src/sign-in/mount";
import { appHref, appPath, isIngress } from "../app-path";
import { startAppearance } from "../appearance";
import favicon from "../brand/favicon.svg";
import { initializeLitSlice } from "../lit-slice/document";
import { FilamentRoot } from "../lit-slice/filament-route";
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
const host = filamentHost();
if (!isIngress() && appPath() === "/login") {
  mountSignIn(root, host.product === "filament" ? "filament" : "workshop");
} else {
  createRoot(root).render(
    <StrictMode>
      <FilamentHost value={host}>
        <FilamentRoot />
      </FilamentHost>
    </StrictMode>,
  );
}
