import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { addSpoolHref } from "../../add-spool/address";
import { CatalogLocale } from "../../catalog/locale";
import { type FilamentPage, getFilament } from "../../data/catalog";
import { heldBack, notesByTile } from "../../data/errata";
import { summary } from "../../data/format";
import { focusArrival } from "../../data/location";
import { fromOf } from "../../data/printer-slot";
import { keys, readValue, resource } from "../../data/query";
import { catalogAddress } from "../../data/remembered-search";
import { colors } from "../../filament-page/colors";
import { datasheet } from "../../filament-page/datasheet";
import { missingDetail } from "../../filament-page/detail-state";
import { materialTiles, printTiles, sizes, tiles } from "../../filament-page/settings";
import { referencesOf } from "../../filament-page/type-references";
import { typeNote } from "../../filament-page/typed";
import { yourSpools } from "../../filament-page/your-spools";
import { attribution, stockChange } from "../../frame";
import { capabilities } from "../../host";
import { link } from "../../link";
import { banner, uniqueId } from "../../ui";
import "./filament-detail.css";

const SCOPE = "filament-filament-detail";
const filamentResource = (id: string, locale: string) =>
  resource(
    [...keys.catalog, "filament", id, locale],
    async (context) => (await getFilament(id, context, locale)) ?? ("missing" as const),
    { staleTime: Infinity },
  );

class FilamentDetail extends LitElement {
  static override properties = { recordId: { attribute: "record-id" }, search: { type: String } };
  declare recordId: string;
  declare search: string;
  private readonly page = new ResourceController<FilamentPage | "missing">(this);
  private readonly section = uniqueId("filament-detail");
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
      this.page.use(
        runtimeFor(this.ownerDocument),
        this.recordId ? filamentResource(this.recordId, locale) : undefined,
      );
    }
  }

  protected override updated() {
    const heading = this.querySelector("h1");
    focusArrival(heading, heading !== null);
  }

  protected override render() {
    const { value, error } = readValue(this.page.value);
    if (!value || value === "missing") return missingDetail("Filament", value === "missing" || !this.recordId, error);
    const { filament } = value;
    const from = capabilities().printers ? fromOf(this.search) : "";
    const held = heldBack(filament.errata);
    const sheetId = `${this.section}-datasheet`;
    const errata = { notes: notesByTile(held), sheetId };
    return html`
      ${link(catalogAddress(), "← Catalog", { className: "back filament-filament-detail-back" })}
      ${error ? banner(`${error} The details shown may be out of date.`, "catalog_unread") : nothing}
      ${this.heading(filament, from)}
      <div class="filament-columns filament-filament-detail-columns">
        <div class="filament-main filament-filament-detail-main">
          ${colors(value, from, `${this.section}-colors`)}
          ${datasheet(filament, SCOPE, sheetId, { held, references: referencesOf(filament) })}
        </div>
        <div class="filament-side filament-filament-detail-side">
          ${tiles({ id: `${this.section}-settings`, title: "Print settings", scope: SCOPE, tiles: printTiles(filament), sources: filament.sources, errata })}
          ${tiles({ id: `${this.section}-material`, title: "Material", scope: SCOPE, tiles: materialTiles(filament), sources: filament.sources, errata })}
          ${sizes(filament, `${this.section}-sizes`)}
        </div>
      </div>
      ${yourSpools(filament.id, "Your spools")}
      ${attribution(value.attribution)}
    `;
  }

  private heading(filament: FilamentPage["filament"], from: string) {
    const first = filament.colors[0];
    return html`<header class="filament-header filament-title filament-filament-detail-heading">
      <div>
        <p class="brand filament-filament-detail-brand">${filament.brand.name}</p>
        <h1 class="filament-filament-detail-page-title" tabindex="-1">${filament.name}</h1>
        <p class="filament-filament-detail-heading-note">${summary(filament.material, filament.diameters, filament.colors.length, filament.diameter_tolerance)}${typeNote(filament)}</p>
      </div>
      ${first ? stockChange(link(addSpoolHref(filament.id, first.id, from), "Add a spool", { className: "pill primary" })) : nothing}
    </header>`;
  }
}

export const element = FilamentDetail;
