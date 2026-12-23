import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { mountSignIn } from "../../host/web/src/sign-in/mount";
import { App } from "./App";
import { WorkshopAccess } from "./access";
import { startAppearance } from "./appearance";
import { initializeLitSlice } from "./lit-slice/document";
import { OverlaySource } from "./overlays/source";
import "@fontsource-variable/figtree";
import "./tokens.css";
import "./styles.css";

const overlay = window.location.pathname === "/overlay";
if (!overlay) startAppearance();
const root = document.getElementById("root");
if (!root) throw new Error("missing root");
initializeLitSlice();
if (window.location.pathname === "/login") mountSignIn(root);
else
  createRoot(root).render(
    <StrictMode>
      {overlay ? (
        <OverlaySource />
      ) : (
        <WorkshopAccess requireProfile={window.location.pathname === "/settings"}>
          <App />
        </WorkshopAccess>
      )}
    </StrictMode>,
  );
