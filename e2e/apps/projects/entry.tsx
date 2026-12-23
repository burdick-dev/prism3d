import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { WorkshopAccess } from "../../../web/src/access";
import { startAppearance } from "../../../web/src/appearance";
import { ProjectsApp } from "../../../web/src/projects/app";
import "@fontsource-variable/figtree";
import "../../../web/src/tokens.css";
import "../../../web/src/styles.css";

const root = document.getElementById("root");
if (!root) throw new Error("Missing Projects test mount");

startAppearance();
createRoot(root).render(
  <StrictMode>
    <WorkshopAccess requireProfile>
      <ProjectsApp />
    </WorkshopAccess>
  </StrictMode>,
);
