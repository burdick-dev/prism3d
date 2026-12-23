import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { WorkshopAccess } from "../access";
import { appHref, appPath } from "../app-path";
import { startAppearance } from "../appearance";
import favicon from "../brand/favicon.svg";
import { initializeLitSlice } from "../lit-slice/document";
import { SignIn } from "../sign-in/sign-in";
import { ProjectsApp } from "./app";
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
createRoot(root).render(
  <StrictMode>
    {standalone && appPath() === "/login" ? (
      <SignIn />
    ) : standalone ? (
      <ProjectsApp standalone />
    ) : (
      <WorkshopAccess requireProfile>
        <ProjectsApp />
      </WorkshopAccess>
    )}
  </StrictMode>,
);
