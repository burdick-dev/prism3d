import { mountSignIn } from "../../host/web/src/sign-in/mount";
import { appPath } from "./app-path";
import { startAppearance } from "./appearance";
import { initializeLitSlice, placePublished } from "./lit-slice/document";
import { mountWorkshopRelease } from "./workshop-release";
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
  void placePublished("printers", "printers-overlay").then(
    (element) => root.append(element),
    () => {
      const message = document.createElement("p");
      message.setAttribute("role", "alert");
      message.textContent = "Streaming overlay could not load. Reload the page to try again.";
      root.append(message);
    },
  );
} else {
  void mountWorkshopRelease(root, path).catch(() => {
    const notice = document.createElement("p");
    notice.setAttribute("role", "alert");
    notice.textContent = "The Workshop could not load. Reload the page to try again.";
    root.replaceChildren(notice);
  });
}
