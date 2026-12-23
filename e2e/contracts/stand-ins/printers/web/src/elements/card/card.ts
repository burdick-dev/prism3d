import { type Resource, ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import "./card.css";

type Identity = { id: string; name: string; model: { name: string } };

function isIdentity(value: unknown): value is Identity {
  return (
    !!value &&
    typeof value === "object" &&
    "id" in value &&
    typeof value.id === "string" &&
    "name" in value &&
    typeof value.name === "string" &&
    "model" in value &&
    value.model !== null &&
    typeof value.model === "object" &&
    "name" in value.model &&
    typeof value.model.name === "string"
  );
}

// The stand-in needs only the identity fields and the caller-controlled disclosure.
class StandInCard extends LitElement {
  static override properties = {
    printerId: { attribute: "printer-id" },
    expanded: { attribute: false },
  };
  declare printerId: string | undefined;
  declare expanded: boolean;
  readonly #fleet = new ResourceController<Identity[]>(this);

  constructor() {
    super();
    this.expanded = true;
  }

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    if (!changes.has("printerId")) return;
    this.#fleet.use(runtimeFor(this.ownerDocument), this.printerId ? fleet : undefined);
  }

  protected override render() {
    const result = this.#fleet.value;
    if (result?.status === "loading") return html`<p role="status">Loading printer…</p>`;
    if (result?.status !== "ready") return nothing;
    const printer = result.data.find(({ id }) => id === this.printerId);
    if (!printer) return nothing;
    return html`<article aria-label=${printer.name}>
      <h2>${printer.name}</h2>
      <p>${printer.model.name}</p>
      <button type="button" aria-expanded=${this.expanded}
        aria-label=${`${this.expanded ? "Hide" : "Show"} details, ${printer.name}`}
        @click=${() => this.disclose(printer.id)}>Details</button>
    </article>`;
  }

  private disclose(printerId: string) {
    this.dispatchEvent(
      new CustomEvent("printers-card-disclosure", { detail: { printerId }, bubbles: true, composed: true }),
    );
  }
}

const fleet: Resource<Identity[]> = {
  owner: { id: "printers" },
  key: ["test-printer-identities"],
  staleTime: Infinity,
  async read({ request }) {
    const response = await request("");
    if (!response.ok) throw new Error(`Printers list returned ${response.status}`);
    const body: unknown = await response.json();
    if (!Array.isArray(body) || !body.every(isIdentity)) throw new Error("Invalid printer identities");
    return body;
  },
};

export { StandInCard as element };
