import type { Prism3dFrame } from "../src/frame/frame";
import "../src/frame/frame";
import { type Access, readAccess } from "../../../shared/web/src/runtime/session";
import type { SettingsRoute } from "../../../shared/web/src/settings";
import { appHref, appPath, commonRoute, isIngress } from "../src/app-path";
import { initializeRelease, placePublished, setReleaseSession } from "../src/release/document";
import { displayProfile } from "../src/release/requests";
import { readReleaseManifest } from "../src/release-manifest";
import { loginPath } from "../src/sign-in/flow";

// The owner app is built separately. This entry does only release access, frame and placement.
export function mountProjectsRelease(root: HTMLElement, standalone: boolean) {
  initializeRelease();
  const frame = document.createElement("prism3d-frame") as Prism3dFrame;
  frame.product = standalone ? "projects" : "prism3d";
  const main = document.createElement("main");
  frame.append(main);
  const verification = document.createElement("main");
  verification.setAttribute("role", "status");
  verification.dataset["state"] = "checking";
  verification.textContent = "Checking workshop access…";
  root.append(verification);
  const view = new ProjectsReleaseView(root, frame, main, verification, standalone);
  view.start();
}

class ProjectsReleaseView {
  #pending: AbortController | undefined;
  #identity: string | undefined;
  #placement: Promise<void> | undefined;

  constructor(
    private readonly root: HTMLElement,
    private readonly frame: Prism3dFrame,
    private readonly main: HTMLElement,
    private readonly verification: HTMLElement,
    private readonly standalone: boolean,
  ) {}

  start() {
    const refresh = () => void this.#refresh();
    refresh();
    window.setInterval(refresh, 30_000);
    for (const event of ["focus", "pageshow", "prism3d:refresh-access"]) window.addEventListener(event, refresh);
    if (isIngress()) window.addEventListener("prism3d:ingress-denied", this.#ingressDenied);
  }

  async #refresh() {
    this.#pending?.abort();
    const pending = new AbortController();
    this.#pending = pending;
    const result = await readAccess(appHref("/").slice(0, -1), pending.signal, { requireProfile: true }).catch(
      () => undefined,
    );
    if (!result || pending.signal.aborted) return;
    if ("status" in result) this.#fail(result.status);
    else this.#apply(result.access);
  }

  #ingressDenied = (event: Event) => {
    this.#pending?.abort();
    const status = event instanceof CustomEvent ? event.detail : undefined;
    this.#fail(status === 403 || status === 503 ? status : 401);
  };

  #fail(status: 401 | 403 | 503) {
    displayProfile(undefined);
    setReleaseSession(null);
    this.frame.style.display = "none";
    if (isIngress()) {
      this.frame.remove();
      this.main.replaceChildren();
      this.#placement = undefined;
    }
    if (status === 401 && !isIngress()) {
      document.location.assign(loginPath(appPath() + document.location.search + document.location.hash));
      return;
    }
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = "Retry";
    button.addEventListener("click", () => void this.#refresh());
    this.verification.setAttribute("role", "alert");
    delete this.verification.dataset["state"];
    this.verification.replaceChildren("Could not verify workshop access. ", button);
    this.root.prepend(this.verification);
  }

  #apply(access: Access) {
    const identity = JSON.stringify(access);
    if (this.#identity !== undefined && this.#identity !== identity) {
      setReleaseSession(null);
      this.frame.remove();
      window.location.reload();
      return;
    }
    this.#identity = identity;
    displayProfile(access.role === "guest" ? undefined : access.profile);
    setReleaseSession({ epoch: 0, access });
    this.frame.accessRole = access.role;
    this.frame.style.removeProperty("display");
    this.verification.remove();
    if (!this.frame.isConnected) this.root.append(this.frame);
    this.#placement ??= this.#place(access);
  }

  async #place(access: Access) {
    const common = this.standalone ? commonRoute(appPath()) : null;
    const name = common?.current ?? "Projects";
    const marker = document.createElement("p");
    marker.setAttribute("role", "status");
    marker.textContent = `Loading ${name}…`;
    this.main.replaceChildren(marker);
    try {
      if (!common) return await this.#projects(marker);
      this.frame.current = common.current;
      const page = await placePublished(common.owner, common.tag);
      if (marker.parentNode !== this.main) return;
      // The Settings manifest publishes this tag with the SettingsRoute input.
      if (common.owner === "settings") this.#prepareSettings(page as SettingsRoute, access);
      this.main.replaceChildren(page);
    } catch {
      marker.setAttribute("role", "alert");
      marker.textContent = `${name} could not load. Reload the page to try again.`;
    }
  }

  async #projects(marker: Node) {
    const page = await placePublished("projects", "projects-page");
    if (marker.parentNode !== this.main) return;
    page.toggleAttribute("standalone", this.standalone);
    page.addEventListener("projects-destination", (event) => {
      if (!(event instanceof CustomEvent)) return;
      if (event.detail === "Library" || event.detail === "Workspace") this.frame.current = event.detail;
    });
    this.main.replaceChildren(page);
  }

  #prepareSettings(page: SettingsRoute, access: Access) {
    page.settingsContext = {
      session: { epoch: 0, access },
      installed: readReleaseManifest(document).apps,
      ingressPath: appHref("/").slice(0, -1),
      standaloneFilament: false,
      climate: false,
      invoiceAi: false,
    };
  }
}
