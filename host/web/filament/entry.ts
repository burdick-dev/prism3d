import "@fontsource-variable/figtree";
import "@prism3d/shared/tokens.css";
import "../../../shared/web/document.css";
import iconUrl from "../../../shared/web/favicon.svg";
import { startAppearance } from "../../../shared/web/src/appearance";
import { appHref, appPath, isIngress } from "../src/app-path";
import { mountFilamentRelease } from "../src/filament/release";
import { mountSignIn } from "../src/sign-in/mount";

startAppearance();
const icon = document.getElementById("icon");
if (icon instanceof HTMLLinkElement) icon.href = appHref(iconUrl);

const root = document.getElementById("root");
if (!root) throw new Error("Missing release root");
const standalone = document.documentElement.dataset["filamentHost"] !== "bundled";
if (!isIngress() && appPath() === "/login") mountSignIn(root, standalone ? "filament" : "workshop");
else mountFilamentRelease(root, standalone);
