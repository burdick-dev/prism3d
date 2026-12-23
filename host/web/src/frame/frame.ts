import type { Access } from "@prism3d/shared/runtime";
import { html, LitElement, nothing, type PropertyValues } from "lit";
import { repeat } from "lit/directives/repeat.js";
import type { Destination } from "../../../../shared/web/src/manifest";
import { appHref, appPath, isIngress, loginPath } from "../app-path";
import { type ReleaseManifest, readReleaseManifest, releaseNavigation } from "../release-manifest";
import { destinationIcons, github, mark, sidebarIcon } from "./icons";
import { PhoneMenu } from "./phone-menu";
import { type Build, filamentBrand, installedBuild, repository, sidebarAbout } from "./sidebar-about";
import { readCollapsed, saveCollapsed } from "./sidebar-preference";
import { SidebarTooltips } from "./tooltips";
import "./frame.css";
import "./sidebar-about.css";
import "./sidebar-help.css";

const products = {
  prism3d: { brand: "Prism3D", menu: "Workshop" },
  filament: { brand: filamentBrand, menu: filamentBrand },
  projects: { brand: "Projects", menu: "Projects" },
};

export type Product = keyof typeof products;
let nextId = 0;

/**
 * The release frame owns chrome only. Append the owning screen as a direct <main> child.
 * Leave current and access-role unset while access is unverified.
 */
export class Prism3dFrame extends LitElement {
  static override properties = {
    product: { type: String },
    current: { type: String },
    accessRole: { type: String, attribute: "access-role" },
    build: { attribute: false },
    collapsed: { type: Boolean, reflect: true, attribute: "data-sidebar-collapsed" },
    aboutOpen: { state: true },
  };

  declare product: Product;
  declare current: string | null;
  declare accessRole: Access["role"] | null;
  declare build: Build;
  declare private collapsed: boolean;
  declare private aboutOpen: boolean;

  readonly #menu = new PhoneMenu(this);
  readonly #tips = new SidebarTooltips(this);
  readonly #id = ++nextId;
  #manifest: ReleaseManifest = { apps: [] };

  constructor() {
    super();
    this.product = "prism3d";
    this.current = null;
    this.accessRole = null;
    this.build = installedBuild;
    this.collapsed = readCollapsed(this.ownerDocument);
    this.aboutOpen = false;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.#manifest = readReleaseManifest(this.ownerDocument);
    this.ownerDocument.addEventListener("keydown", this.#escape);
    this.requestUpdate();
  }

  override disconnectedCallback() {
    this.ownerDocument.removeEventListener("keydown", this.#escape);
    this.#tips.dismiss();
    super.disconnectedCallback();
  }

  protected override createRenderRoot() {
    // Lit owns only the range before this marker. The route's <main> and its
    // contents can render, update, and unmount independently of the chrome.
    const marker = this.ownerDocument.createComment("end of frame chrome");
    this.prepend(marker);
    this.renderOptions.renderBefore = marker;
    return this;
  }

  get #verified() {
    const { current, accessRole: role } = this;
    return current !== null && (role === "guest" || role === "member" || role === "admin");
  }

  protected override willUpdate() {
    if (!this.#verified) this.#menu.reset();
  }

  protected override updated(changed: PropertyValues) {
    if (!changed.has("aboutOpen") || !this.aboutOpen) return;
    const trigger = this.#aboutButton();
    // The disclosure grows above the trigger and can push it out of the scrollport.
    trigger?.focus({ preventScroll: true });
    trigger?.scrollIntoView({ block: "nearest" });
  }

  protected override render() {
    const product = this.product ?? "prism3d";
    const names = products[product] ?? products.prism3d;
    const navId = `prism3d-navigation-${this.#id}`;
    const verified = this.#verified;
    // Standalone Projects has always treated its local host as a profile for navigation.
    const guest = this.accessRole === "guest" && product !== "projects";
    const { primary, settings } = releaseNavigation(this.#manifest, guest);
    return html`
      <aside class="sidebar" ?data-menu-open=${verified && this.#menu.open} @focusout=${this.#menu.leave}>
        <div class="sidebar-top">
          <div class="sidebar-brand" data-product=${product}>${mark}<span>${names.brand}</span></div>
          ${verified ? this.#menuButton(navId, names.menu) : nothing}
        </div>
        <div class="sidebar-middle" @scroll=${trackScroll}>
          ${verified ? this.#navigation(navId, primary, guest, settings) : nothing}
          ${this.collapsed ? nothing : this.#footer(product, verified ? settings : undefined)}
        </div>
        ${this.#widthButton()}
      </aside>`;
  }

  #menuButton(navId: string, title: string) {
    const { open } = this.#menu;
    return html`
      ${open ? html`<span class="sidebar-menu-title">${title}</span>` : nothing}
      <button type="button" class="sidebar-menu-button" aria-label=${open ? nothing : "Menu"}
        aria-expanded=${open} aria-controls=${navId} @click=${this.#menu.toggle}>
        ${open ? "Close" : sidebarIcon("M2 4h16M2 10h16M2 16h16")}
      </button>`;
  }

  #navigation(id: string, primary: readonly Destination[], guest: boolean, settings: Destination | undefined) {
    const page = this.ownerDocument;
    return html`
      <nav id=${id} aria-label="Main" class="sidebar-links">
        ${repeat(
          primary,
          (item) => item.path,
          (item) => this.#link(item, { tip: this.collapsed }),
        )}
        ${guest && !isIngress(page) ? this.#signIn(page) : nothing}
        ${this.#menu.open && settings ? this.#link(settings, { phoneSettings: true }) : nothing}
      </nav>`;
  }

  #signIn(page: Document) {
    const { search, hash } = page.location;
    return this.#link(
      { label: "Sign in", path: loginPath(appPath(page) + search + hash) },
      { tip: this.collapsed, icon: "M10 3h7v14h-7M3 10h10m-4-4 4 4-4 4" },
    );
  }

  #link({ label, path }: Destination, options?: { tip?: boolean; phoneSettings?: boolean; icon?: string }) {
    const { tip = false, phoneSettings = false, icon = destinationIcons[path] } = options ?? {};
    const tips = this.#tips;
    return html`
      <a class=${phoneSettings ? "sidebar-link sidebar-menu-settings" : "sidebar-link"}
        href=${appHref(path, this.ownerDocument)} aria-label=${label} data-sidebar-tooltip=${tip ? path : nothing}
        aria-current=${label === this.current ? "page" : nothing}
        @click=${this.#menu.dismiss} @pointerenter=${tip ? tips.enter : nothing}
        @pointerleave=${tip ? tips.leave : nothing} @focus=${tip ? tips.focus : nothing}
        @blur=${tip ? tips.blur : nothing} @pointerdown=${tip ? tips.pointerDown : nothing}>${
          icon ? sidebarIcon(icon) : nothing
        }<span class="sidebar-link-label">${label}</span>${tip ? tips.label(path, label) : nothing}</a>`;
  }

  #widthButton() {
    const tips = this.#tips;
    const [label, chevron] = this.collapsed
      ? ["Expand sidebar", "m3.5-10 2.5 2.5-2.5 2.5"]
      : ["Collapse sidebar", "m5.5-10-2.5 2.5 2.5 2.5"];
    return html`
      <button class="sidebar-width-button" type="button" aria-label=${label} data-sidebar-tooltip="width" @click=${this.#toggleWidth}
        @pointerenter=${tips.enter} @pointerleave=${tips.leave} @focus=${tips.focus}
        @blur=${tips.blur} @pointerdown=${tips.pointerDown}>
        ${sidebarIcon(`M4 2.5h12A1.5 1.5 0 0 1 17.5 4v12a1.5 1.5 0 0 1-1.5 1.5H4A1.5 1.5 0 0 1 2.5 16V4A1.5 1.5 0 0 1 4 2.5ZM7.5 2.5v15 ${chevron}`)}
        <span class="sidebar-link-label">${label}</span>${this.collapsed ? tips.label("width", label) : nothing}
      </button>`;
  }

  #footer(product: Product, settings: Destination | undefined) {
    const tips = this.#tips;
    const label = "Prism3D on GitHub";
    return html`
      <div class="sidebar-footer">
        <div class="sidebar-help">
          <div class="sidebar-documentation">
            ${sidebarIcon("M10 5C7 3 4 3 2 4v12c2-1 5-1 8 1 3-2 6-2 8-1V4c-2-1-5-1-8 1Zm0 0v12")}
            <span>Documentation</span> <small>Soon</small>
          </div>
          ${sidebarAbout(`prism3d-about-${this.#id}`, product === "filament", this.build, this.aboutOpen, this.#toggleAbout, this.#closeAbout)}
          <a class="sidebar-github" href=${repository} target="_blank" rel="noreferrer" aria-label=${label} data-sidebar-tooltip="github"
            @pointerenter=${tips.enter} @pointerleave=${tips.leave} @focus=${tips.focus}
            @blur=${tips.blur} @pointerdown=${tips.pointerDown}>
            ${github}${tips.label("github", label)}
          </a>
        </div>
        ${settings ? this.#link(settings) : nothing}
      </div>`;
  }

  #aboutButton() {
    return this.querySelector<HTMLButtonElement>(":scope > .sidebar .sidebar-about-button");
  }

  #toggleAbout = () => {
    if (this.aboutOpen) this.#closeAbout();
    else this.aboutOpen = true;
  };

  #closeAbout = () => {
    this.aboutOpen = false;
    this.#aboutButton()?.focus();
  };

  #toggleWidth = () => {
    // Clear tooltips whose controls disappear, but keep the width button's keyboard focus.
    if (this.collapsed || this.aboutOpen) this.#tips.dismiss();
    this.collapsed = !this.collapsed;
    this.aboutOpen = false;
    saveCollapsed(this.ownerDocument, this.collapsed);
  };

  #escape = (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    this.#tips.dismiss();
    if (!event.defaultPrevented) this.#menu.dismiss();
  };
}

function trackScroll({ currentTarget }: Event) {
  if (currentTarget instanceof HTMLElement) {
    currentTarget.style.setProperty("--sidebar-scroll-offset", `${currentTarget.scrollTop}px`);
  }
}

declare global {
  interface HTMLElementTagNameMap {
    "prism3d-frame": Prism3dFrame;
  }
}

customElements.define("prism3d-frame", Prism3dFrame);
