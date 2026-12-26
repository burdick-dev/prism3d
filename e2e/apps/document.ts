import { publishedElement, readReleaseManifest } from "../../host/web/src/release-manifest";
import { startAppearance } from "../../shared/web/src/appearance";
import { elementLoader } from "../../shared/web/src/element-loader";
import type * as Runtime from "../../shared/web/src/runtime";
import type { SectionContext, SettingsRoute } from "../../shared/web/src/settings";
import "@fontsource-variable/figtree";
import "../../shared/web/appearance-canvas.css";
import "../../shared/web/tokens.css";
import "../../shared/web/document.css";
import "./host.css";

interface Route {
  owner: string;
  tag?: string;
}

const mount = document.querySelector("main");
const json = document.querySelector("#isolated-route")?.textContent;
if (!mount || !json) throw new Error("The isolated document is missing its app or route declaration");
const route = JSON.parse(json) as Route;
if (!route.tag) throw new Error(`No ${route.owner} publication for ${location.pathname}`);
const manifest = readReleaseManifest(document);
const specifier = "@prism3d/shared/runtime";
const { installRuntime, readAccess }: typeof Runtime = await import(/* @vite-ignore */ specifier);
const load = elementLoader();
// Some inventory workflows are enabled by installation metadata, but use only
// Filament's own slot projection. No Printers publication or server is supplied.
const peerApis =
  route.owner === "filament" && new URLSearchParams(location.search).get("printers") === "api"
    ? [{ id: "printers", apiBase: "/api/printers/" }]
    : [];
const runtime = installRuntime(document, {
  installed: [{ id: "host", apiBase: "/api/" }, ...manifest.apps, ...peerApis],
  // The fleet collection predates the runtime's directory-shaped API base.
  fetch: (path, init) => fetch(path === "/api/printers/" ? "/api/printers" : path, init),
  placeElement(owner, tag) {
    const publication = publishedElement(manifest, owner, tag);
    if (!publication) return Promise.reject(new Error(`No built publication for ${tag}`));
    return load(publication);
  },
});

startAppearance();
if (route.tag !== "printers-overlay") {
  const result = await readAccess("", new AbortController().signal);
  if ("access" in result) runtime.setSession({ epoch: 1, access: result.access });
}
// Mount the owner's contribution directly, without bringing in the Settings app.
const contribution =
  route.owner === "printers" && new URLSearchParams(location.search).get("element") === "printers-settings";
const screen = await runtime.place(route.owner, contribution ? "printers-settings" : route.tag);
prepareScreen(screen, runtime.session);
mount.append(screen);

function prepareScreen(screen: HTMLElement, session: Runtime.Session | null) {
  const query = new URLSearchParams(location.search);
  if (screen.localName === "printers-settings") {
    if (!session || session.access.role === "guest") throw new Error("Missing Settings session");
    const settings: SectionContext = {
      session: { ...session, access: session.access },
      installed: manifest.apps,
      visible: true,
      ingressPath: "",
      standaloneFilament: false,
      climate: false,
      invoiceAi: false,
      policy: "required",
      returnUrl: new URL(location.href),
      reportAvailable: () => {},
      reportPolicy: () => {},
      navigate: (href) => location.assign(href),
    };
    Object.assign(screen, { settings });
  }
  if (screen.localName === "printers-workshop" && query.has("prusa")) screen.setAttribute("prusa-return", "");
  if (screen.localName === "printers-timelapses" && query.get("view") === "settings") {
    screen.setAttribute("view", "settings");
  }
  if (screen.localName === "printers-plate-check") {
    screen.setAttribute("printer-id", decodeURIComponent(location.pathname.split("/")[2] ?? ""));
  }
  if (screen.localName === "settings-page") {
    (screen as SettingsRoute).settingsContext = {
      session,
      installed: manifest.apps,
      ingressPath: "",
      standaloneFilament: false,
      climate: query.has("climate"),
      invoiceAi: query.has("invoice-ai"),
    };
  }
}
