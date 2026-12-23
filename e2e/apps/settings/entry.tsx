import { readReleaseManifest } from "../../../host/web/src/release-manifest";
import type { SettingsRoute } from "../../../shared/web/src/settings";
import { startAppearance } from "../../../web/src/appearance";
import { initializeLitSlice, placePublished, setLitSession } from "../../../web/src/lit-slice/document";
import "@fontsource-variable/figtree";
import "../../../shared/web/appearance-canvas.css";
import "../../../web/src/tokens.css";
import "../../../web/src/styles.css";

const settingsMount = document.getElementById("settings");
if (!settingsMount) throw new Error("Missing Settings mount point");

startAppearance();
initializeLitSlice();
const runtimeSpecifier = "@prism3d/shared/runtime";
const { readAccess }: typeof import("../../../shared/web/src/runtime") = await import(/* @vite-ignore */ runtimeSpecifier);
const result = await readAccess("", new AbortController().signal, { requireProfile: true });
const session = "access" in result ? { epoch: 0, access: result.access } : null;
setLitSession(session);

const route = await placePublished("settings", "settings-page");
if (!("settingsContext" in route)) throw new Error("Settings publication is missing its context input");
(route as SettingsRoute).settingsContext = {
  session,
  installed: readReleaseManifest(document).apps,
  ingressPath: "",
  standaloneFilament: false,
  climate: false,
  invoiceAi: false,
};
settingsMount.append(route);
