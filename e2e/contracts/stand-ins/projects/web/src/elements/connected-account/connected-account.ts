import { type Resource, ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import type { SectionContext } from "../../../../../../../../shared/web/src/settings";
import "./connected-account.css";

const myMiniFactory: Resource<boolean> = {
  owner: { id: "projects" },
  key: ["test-account-availability"],
  async read({ request }) {
    const response = await request("community-accounts/myminifactory");
    if (response.status === 404) return false;
    if (!response.ok) throw new Error(`Account status returned ${response.status}`);
    const body: unknown = await response.json();
    return !!body && typeof body === "object" && "enabled" in body && body.enabled === true;
  },
};

// Unlike the other contributions, Settings can ask this one to check availability while still hidden.
class StandInAccount extends LitElement {
  static override properties = {
    settings: { attribute: false },
    readWhileHidden: { attribute: false },
  };
  declare settings: SectionContext | undefined;
  declare readWhileHidden: boolean | undefined;
  readonly #available = new ResourceController<boolean>(this);

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate() {
    const active = this.settings && (this.settings.visible || this.readWhileHidden);
    this.#available.use(active ? runtimeFor(this.ownerDocument) : undefined, active ? myMiniFactory : undefined);
  }

  protected override updated() {
    const availability = this.#available.value;
    if (availability?.status === "ready") this.settings?.reportAvailable(availability.data);
  }

  protected override render() {
    if (!this.settings?.visible) return nothing;
    return html`<fieldset aria-label="MyMiniFactory"><strong>MyMiniFactory</strong></fieldset>`;
  }
}

export { StandInAccount as element };
