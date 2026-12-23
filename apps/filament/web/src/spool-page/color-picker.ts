import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { FilamentCombobox } from "../add-spool/filament-combobox";
import { type Color, type FilamentPage, getFilament } from "../data/catalog";
import { keys, readValue, resource } from "../data/query";
import { attribution } from "../frame";
import { swatch } from "../swatch";
import { loading, problem, spoolId } from "./markup";

export const filamentResource = (id: string) =>
  resource([...keys.catalog, "filament", id], (context) => getFilament(id, context), { staleTime: Infinity });

class ColorPicker extends LitElement {
  static override properties = {
    chosen: { attribute: false },
    credit: { attribute: false },
    onColor: { attribute: false },
    filament: { state: true },
  };
  declare chosen: string | null;
  declare credit: boolean;
  declare onColor: (id: string | null) => void;
  declare private filament: string | undefined;
  private readonly catalog = new ResourceController<FilamentPage | null>(this);
  private readonly search = new FilamentCombobox(this);
  private readonly name = spoolId();

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    if (!changes.has("filament")) return;
    const id = this.filament;
    this.catalog.use(id ? runtimeFor(this.ownerDocument) : undefined, id ? filamentResource(id) : undefined);
  }

  protected override render() {
    return html`${this.search.view({
      chosen: this.filament ?? "",
      name: null,
      offerBlank: false,
      credit: this.credit && !this.filament,
      scope: "filament-spool-detail",
      onStart: (start) => {
        if (start.kind !== "filament") return;
        this.filament = start.id;
        this.onColor(null);
      },
    })}
    ${this.filament ? this.colors() : nothing}`;
  }

  private colors() {
    const { value, error } = readValue(this.catalog.value);
    return html`${error ? problem(value ? `${error} The colors may be out of date.` : error) : nothing}
      ${
        value
          ? html`<div class="link-colors filament-spool-detail-color-list" role="radiogroup" aria-label="Color">
        <span class="link-colors-label filament-spool-detail-key">Color</span>${value.filament.colors.map((color) => this.color(color))}
      </div>${this.credit ? attribution(value.attribution) : nothing}`
          : error
            ? nothing
            : loading()
      }`;
  }

  private color(color: Color) {
    const hex = color.hex ? `#${color.hex.replace(/^#/, "").toUpperCase()}` : "";
    return html`<label class="link-color filament-spool-detail-link-color">
      <input type="radio" class="filament-spool-detail-radio" name=${this.name} .checked=${this.chosen === color.id}
      @change=${() => this.onColor(color.id)}>
      ${swatch({ hex: color.hex, hexes: color.hexes, size: 16 })}
      <span class="link-color-name filament-spool-detail-link-color-name">${color.name}</span><span class="link-color-hex">${hex}</span>
    </label>`;
  }
}

customElements.define("filament-detail-color-picker", ColorPicker);

export function colorPicker(chosen: string | null, onColor: (id: string | null) => void, credit = false) {
  return html`<filament-detail-color-picker .chosen=${chosen} .onColor=${onColor} .credit=${credit}></filament-detail-color-picker>`;
}
