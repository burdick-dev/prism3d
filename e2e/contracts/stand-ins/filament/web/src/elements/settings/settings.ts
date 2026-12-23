import { type Resource, ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import type { SectionContext } from "../../../../../../../../shared/web/src/settings";
import "./settings.css";

const clients: Resource<boolean> = {
  owner: { id: "filament" },
  key: ["test-client-availability"],
  async read({ request }) {
    const response = await request("clients");
    return response.status !== 404;
  },
};

// Implements just the chosen capability of the section, not its client management UI.
class StandInSettings extends LitElement {
  static override properties = { settings: { attribute: false } };
  declare settings: SectionContext | undefined;
  readonly #available = new ResourceController<boolean>(this);

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate() {
    const active = this.settings?.session.access.role === "admin";
    this.#available.use(active ? runtimeFor(this.ownerDocument) : undefined, active ? clients : undefined);
  }

  protected override updated() {
    const current = this.#available.value;
    if (current?.status === "ready") this.settings?.reportAvailable(current.data);
  }

  protected override render() {
    const current = this.#available.value;
    return this.settings?.visible && current?.status === "ready" && current.data
      ? html`<h2>Filament API clients</h2>`
      : nothing;
  }
}

export { StandInSettings as element };
