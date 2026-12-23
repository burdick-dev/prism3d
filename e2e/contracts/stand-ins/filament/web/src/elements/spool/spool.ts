import { type DataOwner, ResourceController, type ResourceKey, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import "./spool.css";

type Spool = Readonly<{ code: string; grams: number; color: string | null }>;

function changedSpools(event: MessageEvent): readonly ResourceKey[] {
  let data: unknown;
  try {
    data = JSON.parse(String(event.data));
  } catch {
    return [];
  }
  if (!data || typeof data !== "object" || Array.isArray(data)) return [];
  if (!("ids" in data)) return [["spool"]];
  if (!Array.isArray(data.ids) || !data.ids.every((id: unknown) => typeof id === "string")) return [];
  return data.ids.map((id) => ["spool", id]);
}

const owner: DataOwner = { id: "filament", changes: { path: "events", events: { spools: changedSpools } } };

function readColor(color: unknown) {
  if (color === null) return null;
  if (color && typeof color === "object" && "name" in color && typeof color.name === "string") return color.name;
  throw new Error("Invalid stock color");
}

function readStock(body: unknown, code: string): Spool {
  if (
    !body ||
    typeof body !== "object" ||
    !("code" in body) ||
    body.code !== code ||
    !("remaining_grams" in body) ||
    typeof body.remaining_grams !== "number" ||
    body.remaining_grams < 0 ||
    !("color" in body)
  ) {
    throw new Error("Invalid stock response");
  }
  return { code, grams: body.remaining_grams, color: readColor(body.color) };
}

class Refused extends Error {
  constructor(readonly status: number) {
    super(`Stock request returned ${status}`);
  }
}

// Test publication: render the observable contract from API data; do not reuse the owner's element or resource.
class StandInSpool extends LitElement {
  static override properties = {
    code: { attribute: "spool-code" },
    label: { attribute: "material-label" },
    view: { attribute: "view" },
  };

  declare code: string | undefined;
  declare label: string | undefined;
  declare view: string | undefined;
  readonly #stock = new ResourceController<Spool | null>(this);

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    if (!changes.has("code")) return;
    const code = this.code?.trim().toUpperCase();
    this.#stock.use(
      code ? runtimeFor(this.ownerDocument) : undefined,
      code
        ? {
            owner,
            key: ["spool", code],
            async read({ request, session: { access } }) {
              const headers = new Headers({ Accept: "application/json" });
              if (access.role !== "guest") headers.set("X-Filament-If-Profile", access.profile);
              const result = await request(`spools/${encodeURIComponent(code)}`, { headers });
              if (result.status === 404) return null;
              if (!result.ok) throw new Refused(result.status);
              return readStock(await result.json(), code);
            },
          }
        : undefined,
    );
  }

  #reading({ code, grams, color }: Spool) {
    const weight = html`<data aria-label="Remaining weight" value=${String(grams)}>${Math.round(grams)} g</data>`;
    return this.view === "weight"
      ? weight
      : html`<p>${color ?? this.label ?? "Spool"} ${weight}</p>
        <a href=${`/filament/spools/${encodeURIComponent(code)}`}>Open spool →</a>`;
  }

  protected override render() {
    const value = this.#stock.value;
    if (value?.status === "ready" && value.data) return this.#reading(value.data);
    if (value?.status === "failed" && !(value.error instanceof Refused && [401, 403].includes(value.error.status))) {
      const alert = value.data ? "Spool may be out of date" : "Spool unavailable";
      return html`<p role="alert" aria-label=${alert}>${alert}</p>
        <button type="button" @click=${() => this.#stock.retry()}>Try again</button>
        ${value.data ? this.#reading(value.data) : nothing}`;
    }
    const states = {
      ready: "Spool not found",
      loading: "Loading spool",
      failed: "Spool access required",
      "signed-out": "Spool access required",
      "not-installed": "Filament not installed",
    };
    const status = states[value?.status ?? "ready"];
    return html`<p role="status" aria-label=${status}>${status}</p>`;
  }
}

export { StandInSpool as element };
