import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { mountSignIn } from "../../host/web/src/sign-in/mount";
import { App } from "./App";
import { WorkshopAccess } from "./access";
import { appPath } from "./app-path";
import { startAppearance } from "./appearance";
import { initializeLitSlice } from "./lit-slice/document";
import { placePrintersRoute } from "./lit-slice/printers-route";
import "@fontsource-variable/figtree";
import "./tokens.css";
import "./styles.css";

const path = appPath();
if (path !== "/overlay") startAppearance();
const root = document.getElementById("root");
if (!root) throw new Error("missing root");
initializeLitSlice();
if (path === "/login") mountSignIn(root);
else if (path === "/overlay") {
  document.documentElement.dataset["overlay"] = "";
  void placePrintersRoute("/overlay").then(
    (element) => root.append(element),
    () => {
      const message = document.createElement("p");
      message.setAttribute("role", "alert");
      message.textContent = "Streaming overlay could not load. Reload the page to try again.";
      root.append(message);
    },
  );
} else {
  createRoot(root).render(
    <StrictMode>
      <WorkshopAccess requireProfile={path === "/settings" || path === "/production"}>
        <App />
      </WorkshopAccess>
    </StrictMode>,
  );
}
