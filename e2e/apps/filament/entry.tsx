import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { WorkshopAccess } from "../../../web/src/access";
import { startAppearance } from "../../../web/src/appearance";
import { FilamentApp } from "../../../web/src/filament/app";
import { FilamentHost, filamentHost } from "../../../web/src/filament/host";
import { initializeLitSlice } from "../../../web/src/lit-slice/document";
import "@fontsource-variable/figtree";
import "../../../web/src/tokens.css";
import "../../../web/src/styles.css";
import "../../../web/src/filament/filament.css";

const root = document.getElementById("root");
if (!root) throw new Error("Missing Filament test mount");

startAppearance();
initializeLitSlice();
createRoot(root).render(
  <StrictMode>
    <FilamentHost value={filamentHost()}>
      <WorkshopAccess>
        <main>
          <FilamentApp />
        </main>
      </WorkshopAccess>
    </FilamentHost>
  </StrictMode>,
);
