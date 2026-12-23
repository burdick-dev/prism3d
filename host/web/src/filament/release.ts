import { elementLoader } from "@prism3d/shared/elements";
import { type Access, type BrowserRuntime, installRuntime } from "@prism3d/shared/runtime";
import type { SettingsRoute } from "../../../../shared/web/src/settings";
import { appHref, appPath, isIngress } from "../app-path";
import "../frame/frame";
import { accessTransport, type FailureStatus, trackAccess } from "../release-access";
import { publishedElement, readReleaseManifest } from "../release-manifest";
import { showAccessFailure } from "./access-failure";

export function mountFilamentRelease(root: HTMLElement, standalone: boolean, load = elementLoader()) {
  const page = root.ownerDocument;
  const manifest = readReleaseManifest(page);
  const ingressPath = appHref("/").slice(0, -1);
  const settings = standalone && appPath() === "/settings";
  let denied: (status: FailureStatus) => void = () => {};
  const runtime: BrowserRuntime = installRuntime(page, {
    installed: [{ id: "host", apiBase: "/api/" }, ...manifest.apps],
    ingressPath,
    fetch: accessTransport(
      (status) => denied(status),
      () => runtime.session?.access,
    ),
    placeElement: (owner, tag) => {
      const element = publishedElement(manifest, owner, tag);
      if (!element) return Promise.reject(new Error(`No publication for ${tag}`));
      return load(element);
    },
  });
  const frame = page.createElement("prism3d-frame");
  frame.product = standalone ? "filament" : "prism3d";
  const main = page.createElement("main");
  const notice = page.createElement("div");
  const outlet = page.createElement("div");
  main.append(notice, outlet);
  notice.setAttribute("role", "status");
  notice.textContent = "Checking workshop access…";
  frame.append(main);
  root.replaceChildren(frame);

  let mounting: Promise<HTMLElement> | undefined;
  function place() {
    return settings ? runtime.place("settings", "settings-page") : runtime.place("filament", "filament-inventory");
  }
  function show(access: Access) {
    frame.current = settings ? "Settings" : "Filament";
    frame.accessRole = access.role;
    notice.hidden = true;
    outlet.hidden = false;
    mounting ??= place();
    const request = mounting;
    void request.then(
      (screen) => {
        if (mounting !== request || !runtime.session) return;
        if (screen.localName === "settings-page" && "settingsContext" in screen) {
          (screen as SettingsRoute).settingsContext = {
            session: runtime.session,
            installed: manifest.apps,
            ingressPath,
            standaloneFilament: true,
            climate: true,
            invoiceAi: true,
          };
        }
        if (screen.localName === "filament-inventory" && "active" in screen) screen.active = true;
        if (screen.parentNode !== outlet) outlet.replaceChildren(screen);
      },
      () => {
        if (mounting !== request || !runtime.session) return;
        notice.hidden = false;
        notice.setAttribute("role", "alert");
        notice.textContent = `${settings ? "Settings" : "Filament"} could not load. Reload the page to try again.`;
      },
    );
  }
  function failed(status: FailureStatus, retry: () => void) {
    frame.current = null;
    frame.accessRole = null;
    outlet.hidden = true;
    const screen = outlet.firstElementChild;
    if (screen?.localName === "filament-inventory" && "active" in screen) screen.active = false;
    notice.hidden = false;
    notice.removeAttribute("role");
    notice.textContent = "";
    if (isIngress()) {
      mounting = undefined;
      outlet.replaceChildren();
    }
    // Replace the previous Lit root together with its DOM.
    const message = page.createElement("div");
    notice.append(message);
    showAccessFailure(message, status, retry, isIngress());
  }
  const tracked = trackAccess(runtime, { show, failed }, settings);
  denied = tracked.deny;
  return () => {
    tracked.dispose();
    root.replaceChildren();
  };
}
