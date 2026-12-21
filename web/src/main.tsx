import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { WorkshopAccess } from "./access";
import { startAppearance } from "./appearance";
import "@fontsource-variable/figtree";
import "./tokens.css";
import "./styles.css";

startAppearance();
const root = document.getElementById("root");
if (!root) throw new Error("missing root");
createRoot(root).render(
  <StrictMode>
    {window.location.pathname === "/login" ? (
      <App />
    ) : (
      <WorkshopAccess requireProfile={window.location.pathname === "/settings"}>
        <App />
      </WorkshopAccess>
    )}
  </StrictMode>,
);
