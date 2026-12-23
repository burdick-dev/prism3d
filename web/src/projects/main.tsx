import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { mountSignIn } from "../../../host/web/src/sign-in/mount";
import favicon from "../../../shared/web/favicon.svg";
import { WorkshopAccess } from "../access";
import { appHref, appPath } from "../app-path";
import { startAppearance } from "../appearance";
import { initializeLitSlice } from "../lit-slice/document";
import { ProjectsRoute } from "../lit-slice/projects-route";
import "@fontsource-variable/figtree";
import "../tokens.css";
import "../styles.css";

startAppearance();
const icon = document.getElementById("icon");
if (icon instanceof HTMLLinkElement) icon.href = appHref(favicon);

const root = document.getElementById("root");
if (!root) throw new Error("missing root");
initializeLitSlice();
const standalone = import.meta.env.MODE === "standalone";
if (standalone && appPath() === "/login") mountSignIn(root);
else
  createRoot(root).render(
    <StrictMode>
      <WorkshopAccess requireProfile>
        <ProjectsRoute standalone={standalone} />
      </WorkshopAccess>
    </StrictMode>,
  );
