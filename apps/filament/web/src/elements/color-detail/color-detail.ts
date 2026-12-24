import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { addSpoolHref } from "../../add-spool/address";
import { CatalogLocale, displayColorName } from "../../catalog/locale";
import { catalogSwatch } from "../../catalog/swatches";
import { colorCard, productDetails } from "../../color-page/cards";
import { colorMeta } from "../../color-page/color-values";
import { type ColorPage, filamentHref, getColor } from "../../data/catalog";
import { focusArrival } from "../../data/location";
import { fromOf } from "../../data/printer-slot";
import { keys, readValue, resource } from "../../data/query";
import { missingDetail } from "../../filament-page/detail-state";
import { printTiles, tiles } from "../../filament-page/settings";
import { yourSpools } from "../../filament-page/your-spools";
import { attribution, stockChange } from "../../frame";
import { capabilities } from "../../host";
import { focusLabelCard, labelCard } from "../../label-card";
import { link } from "../../link";
import { swatch } from "../../swatch";
import { banner, uniqueId } from "../../ui";
import "./color-detail.css";

const SCOPE = "filament-color-detail";
const colorResource = (id: string, locale: string) =>
  resource(
    [...keys.catalog, "color", id, locale],
    async (context) => (await getColor(id, context, locale)) ?? ("missing" as const),
    {
      staleTime: Infinity,
    },
  );

class FilamentColorDetail extends LitElement {
  static override properties = { recordId: { attribute: "record-id" }, search: { type: String } };
  declare recordId: string;
  declare search: string;
  private readonly page = new ResourceController<ColorPage | "missing">(this);
  private readonly section = uniqueId("color-detail");
  private readonly locale = new CatalogLocale(this);
  private readLocale = "";

  constructor() {
    super();
    this.recordId = "";
    this.search = "";
  }

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changed: ReadonlyMap<PropertyKey, unknown>) {
    const locale = this.locale.value;
    if (changed.has("recordId") || this.readLocale !== locale) {
      this.readLocale = locale;
      this.page.use(runtimeFor(this.ownerDocument), this.recordId ? colorResource(this.recordId, locale) : undefined);
    }
  }

  protected override updated() {
    const heading = this.querySelector("h1");
    focusArrival(heading, heading !== null);
  }

  protected override render() {
    const { value, error } = readValue(this.page.value);
    if (!value || value === "missing") return missingDetail("Color", value === "missing" || !this.recordId, error);
    const { filament, color } = value;
    const back = filamentHref(filament.id);
    return html`
      ${link(back, `← ${filament.name}`, { className: "back filament-color-detail-back" })}
      ${error ? banner(`${error} The details shown may be out of date.`, "catalog_unread") : nothing}
      ${this.heading(value)}
      <div class="color-columns filament-color-detail-columns">
        <div class="color-main filament-color-detail-main">
          ${colorCard(color, `${this.section}-color`, value.approximate_swatch)}
          ${productDetails(filament, color, `${this.section}-product`)}
        </div>
        <div class="color-side filament-color-detail-side">
          ${yourSpools(filament.id, "Your spools of this color", color.id)}
          ${tiles({
            id: `${this.section}-settings`,
            title: "Print settings",
            note: "The same for every color",
            scope: SCOPE,
            tiles: printTiles(filament).slice(0, 2),
            sources: filament.sources,
            extra: link(back, `All settings on ${filament.name} →`, {
              className: "more filament-color-detail-store-link",
            }),
          })}
          ${labelCard({ color: color.id })}
        </div>
      </div>
      ${attribution(value.attribution)}
    `;
  }

  private heading({ filament, color, owned, localized_name, approximate_swatch }: ColorPage) {
    const from = capabilities().printers ? fromOf(this.search) : "";
    const name = displayColorName(color.name, localized_name);
    const originalId = name !== color.name ? `${this.section}-original` : nothing;
    return html`<header class="filament-title color-title filament-color-detail-heading">
      ${swatch({ ...catalogSwatch(color, approximate_swatch), size: 64 })}
      <div class="filament-color-detail-heading-text">
        <p class="brand filament-color-detail-brand">${filament.brand.name} ${filament.name}</p>
        <h1 class="filament-color-detail-page-title" tabindex="-1" aria-describedby=${originalId}>${name}</h1>
        <p class="filament-color-detail-heading-note">${colorMeta(filament, color, owned)}</p>
        ${
          originalId === nothing
            ? nothing
            : html`
          <p id=${originalId} class="filament-color-detail-original-name">Manufacturer color name: <bdi>${color.name}</bdi></p>
        `
        }
      </div>
      <div class="color-head-actions filament-color-detail-actions">
        <button type="button" class="pill secondary" @click=${() => focusLabelCard(this)}>Print label</button>
        ${stockChange(link(addSpoolHref(filament.id, color.id, from), "Add a spool", { className: "pill primary" }))}
      </div>
    </header>`;
  }
}

export const element = FilamentColorDetail;
