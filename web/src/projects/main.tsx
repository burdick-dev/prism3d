import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { WorkshopAccess } from "../access";
import { startAppearance } from "../appearance";
import favicon from "../brand/favicon.svg";
import { ProjectsApp } from "./app";
import "@fontsource-variable/figtree";
import "../tokens.css";
import "../styles.css";

startAppearance();
const icon = document.getElementById("icon");
if (icon instanceof HTMLLinkElement) icon.href = favicon;

const root = document.getElementById("root");
if (!root) throw new Error("missing root");
createRoot(root).render(
  <StrictMode>
    {import.meta.env.MODE === "standalone" ? (
      <ProjectsApp standalone />
    ) : (
      <WorkshopAccess requireProfile>
        <ProjectsApp />
      </WorkshopAccess>
    )}
  </StrictMode>,
);
