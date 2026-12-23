import "@fontsource-variable/figtree";
import { mountSignIn } from "../../host/web/src/sign-in/mount";
import { startAppearance } from "../../shared/web/src/appearance";
import favicon from "../../shared/web/favicon.svg";
import { appHref, appPath, isIngress } from "../src/app-path";
import { mountProjectsRelease } from "./release";
import "../src/tokens.css";
import "../src/styles.css";

startAppearance();
const icon = document.getElementById("icon");
if (icon instanceof HTMLLinkElement) icon.href = appHref(favicon);

const root = document.getElementById("root");
if (!root) throw new Error("missing root");
const standalone = import.meta.env.MODE === "standalone";
if (standalone && !isIngress() && appPath() === "/login") mountSignIn(root);
else mountProjectsRelease(root, standalone);
