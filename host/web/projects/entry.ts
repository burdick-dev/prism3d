import "@fontsource-variable/figtree";
import "../../../shared/web/foundation-tokens.css";
import favicon from "../../../shared/web/favicon.svg";
import { startAppearance } from "../../../shared/web/src/appearance";
import { appHref, appPath, isIngress } from "../src/app-path";
import { mountSignIn } from "../src/sign-in/mount";
import { mountProjectsRelease } from "./release";
import "../src/release/styles.css";

startAppearance();
const icon = document.getElementById("icon");
if (icon instanceof HTMLLinkElement) icon.href = appHref(favicon);

const root = document.getElementById("root");
if (!root) throw new Error("missing root");
const standalone = import.meta.env.MODE === "projects-standalone";
if (standalone && !isIngress() && appPath() === "/login") mountSignIn(root);
else mountProjectsRelease(root, standalone);
