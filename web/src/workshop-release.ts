import { showAccessFailure } from "../../host/web/src/filament/access-failure";
import { Prism3dFrame } from "../../host/web/src/frame/frame";
import { type FailureStatus, trackAccess } from "../../host/web/src/release-access";
import { readReleaseManifest } from "../../host/web/src/release-manifest";
import type { Access, BrowserRuntime } from "../../shared/web/src/runtime";
import type { SettingsContext, SettingsRoute } from "../../shared/web/src/settings";
import { appHref, displayProfile } from "./app-path";
import { placePublished, releaseRuntime } from "./release/document";
import { configurePrinterRoute, workshopRoute } from "./workshop-route";

/** The Host admits the document; the selected release manifest admits its publications. */
export async function mountWorkshopRelease(root: HTMLElement, path: string) {
  const view = new WorkshopRelease(root, path, await releaseRuntime());
  const guard = trackAccess(view.runtime, view, path === "/settings" || path === "/production");
  return () => {
    guard.dispose();
    displayProfile(undefined);
    root.replaceChildren();
  };
}

class WorkshopRelease {
  private readonly frame: Prism3dFrame;
  private readonly outlet: HTMLElement;
  private readonly notice: HTMLElement;
  private placement: Promise<void> | undefined;

  constructor(
    private readonly root: HTMLElement,
    private readonly path: string,
    readonly runtime: BrowserRuntime,
  ) {
    const page = root.ownerDocument;
    this.frame = new Prism3dFrame();
    this.outlet = page.createElement("main");
    this.notice = page.createElement("main");
    this.notice.setAttribute("aria-label", "Workshop access");
    this.frame.append(this.outlet);
    this.notice.setAttribute("role", "status");
    this.notice.dataset["state"] = "checking";
    this.notice.textContent = "Checking workshop access…";
    this.root.replaceChildren(this.notice);
  }

  show = (access: Access) => {
    displayProfile(access.role === "guest" ? undefined : access.profile);
    const route = workshopRoute(this.path, access);
    this.frame.current = route.current;
    this.frame.accessRole = access.role;
    this.notice.remove();
    if (!this.frame.isConnected) this.root.append(this.frame);
    this.placement ??= this.place(route);
  };

  failed = (status: FailureStatus, retry: () => void) => {
    // Detach owner controllers before clearing access, so a temporary outage can resume the same visit.
    this.frame.remove();
    this.runtime.setSession(null);
    this.notice.removeAttribute("role");
    delete this.notice.dataset["state"];
    const message = this.root.ownerDocument.createElement("div");
    this.notice.replaceChildren(message);
    this.root.prepend(this.notice);
    if (status !== 503) this.replaced();
    showAccessFailure(message, status, retry, false);
  };

  replaced = () => {
    displayProfile(undefined);
    this.placement = undefined;
    this.outlet.replaceChildren();
    this.frame.remove();
  };

  private async place(route: ReturnType<typeof workshopRoute>) {
    const marker = this.outlet.ownerDocument.createElement("p");
    marker.setAttribute("role", "status");
    marker.textContent = `Loading ${route.current}…`;
    this.outlet.replaceChildren(marker);
    try {
      const node = await placePublished(route.owner, route.tag);
      if (!this.active(marker)) return;
      configurePrinterRoute(route, new URLSearchParams(location.search), node);
      if (route.owner === "settings") this.prepareSettings(node);
      this.outlet.replaceChildren(node);
    } catch {
      if (!this.active(marker)) return;
      marker.setAttribute("role", "alert");
      marker.dataset["error"] = "publication_unavailable";
      marker.textContent = `${route.current} could not load. Reload the page to try again.`;
    }
  }

  private active(marker: HTMLElement) {
    if (marker.parentElement !== this.outlet) return false;
    if (this.runtime.session) return true;
    this.placement = undefined;
    return false;
  }

  private prepareSettings(node: HTMLElement) {
    if (node.localName !== "settings-page" || !("settingsContext" in node))
      throw new Error("Expected the Settings publication");
    const context: SettingsContext = {
      session: this.runtime.session,
      installed: readReleaseManifest(node.ownerDocument).apps,
      ingressPath: appHref("/").slice(0, -1),
      standaloneFilament: false,
      climate: true,
      invoiceAi: true,
    };
    // The manifest-selected settings-page publication supplies this property.
    (node as SettingsRoute).settingsContext = context;
  }
}
