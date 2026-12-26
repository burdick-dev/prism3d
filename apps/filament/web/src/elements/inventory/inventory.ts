import { html, LitElement, nothing } from "lit";
import { currentPlace, focusArrival, navigate, navigationEvent } from "../../data/location";
import { MY_SPOOLS, mySpoolsAddress } from "../../data/remembered-search";
import { access, signInHere } from "../../host";
import { link } from "../../link";
import { publication } from "../../publication";
import { routeAt, scannedSpool } from "../../routes";
import "./inventory.css";

/** Layout only: match the address and place its owner element with route inputs. */
class Inventory extends LitElement {
  static override properties = { active: { attribute: false } };
  declare active: boolean;
  #path: string | undefined;

  constructor() {
    super();
    this.active = true;
  }

  override connectedCallback() {
    super.connectedCallback();
    window.addEventListener("popstate", this.#arrive);
    window.addEventListener(navigationEvent, this.#arrive);
    this.#arrive();
  }

  override disconnectedCallback() {
    window.removeEventListener("popstate", this.#arrive);
    window.removeEventListener(navigationEvent, this.#arrive);
    super.disconnectedCallback();
  }

  #arrive = () => {
    const { path, search } = currentPlace();
    if (path === "/filament" || !path) {
      navigate(search ? MY_SPOOLS + search : mySpoolsAddress(), true);
      return;
    }
    const scan = scannedSpool(path);
    if (scan) {
      navigate(`/filament/spools/${scan}${search}`, true);
      return;
    }
    if (this.#path !== undefined && this.#path !== path) this.setAttribute("data-filament-arrival", "");
    if (this.#path !== path && !routeAt(path)?.keepScroll) window.scrollTo(0, 0);
    this.#path = path;
    this.requestUpdate();
  };

  protected override createRenderRoot() {
    return this;
  }

  protected override updated() {
    if (!routeAt(this.#path ?? "")) focusArrival(this.querySelector("h1"));
  }

  protected override render() {
    if (this.#path === undefined) return nothing;
    const { path, search } = currentPlace();
    const route = routeAt(path);
    if (!route) {
      return html`<div class="empty">
        <h1 tabindex="-1">Page not found</h1>
        <p>There is nothing at this address.</p>
        ${link(MY_SPOOLS, "Go to my spools")}
      </div>`;
    }
    if (route.requiresMember && access().role === "guest") {
      return html`<p><a class="link-chip" href=${signInHere()}>Sign in</a> to change filament inventory.</p>`;
    }
    return publication(route.tag, (node) => {
      if (node.getAttribute("search") !== search) node.setAttribute("search", search);
      if (route.id && node.getAttribute("record-id") !== route.id) node.setAttribute("record-id", route.id);
      if ("active" in node) node.active = this.active;
    });
  }
}

export { Inventory as element };
