import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { climateBindings, climateFor, climateReadings, placeRoleLabels } from "../data/place-climate";
import { access, capabilities } from "../host";

type Owner = "filament-places" | "filament-place-detail";

class PlaceClimate extends LitElement {
  static override properties = {
    code: { attribute: false },
    scope: { attribute: false },
  };
  declare code: string | undefined;
  declare scope: Owner;
  private readonly bindings = new ResourceController<Awaited<ReturnType<typeof climateBindings.read>>>(this);
  private readonly readings = new ResourceController<Parameters<typeof climateFor>[2]>(this);
  private following: Parameters<typeof climateReadings>[0] | undefined;

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    if (capabilities().climate) this.bindings.use(runtimeFor(this.ownerDocument), climateBindings);
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    const value = this.bindings.value;
    const bindings = value?.status === "ready" ? value.data : undefined;
    const detailChanged = this.scope === "filament-place-detail" && changes.has("code");
    if (bindings === this.following && !detailChanged) return;
    const needed =
      this.scope === "filament-place-detail" ? bindings?.filter(({ place }) => place === this.code) : bindings;
    const resource = needed && climateReadings(needed);
    this.following = bindings;
    this.readings.use(resource ? runtimeFor(this.ownerDocument) : undefined, resource);
  }

  protected override render() {
    if (!this.code || !this.following) return nothing;
    const readings = this.readings.value;
    if (readings?.status === "loading") return nothing;
    const climate = climateFor(this.code, this.following, readings?.status === "ready" ? readings.data : []);
    if (!climate.length) return nothing;
    const admin = access().role === "admin";
    return html`<ul class=${`${this.scope}-climate place-climate`} aria-label="External climate">
      ${climate.map(
        ({ role, value, device }, index) => html`<li class=${`${this.scope}-climate-item`} data-reading=${value}>
        <span class=${value === "Unavailable" ? "" : "filament-inventory-visually-hidden"}>${placeRoleLabels[role]} </span>
        <strong class=${`${this.scope}-climate-value`}>${value}</strong>
        ${
          admin && device && device !== climate[index + 1]?.device
            ? html`<small class=${`${this.scope}-climate-device`}>${device}</small>`
            : nothing
        }
      </li>`,
      )}
    </ul>`;
  }
}

export function placeClimate(code: string, scope: Owner = "filament-places") {
  return html`<filament-place-climate .code=${code} .scope=${scope}></filament-place-climate>`;
}

customElements.define("filament-place-climate", PlaceClimate);
