import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import type { FilamentPage } from "../data/catalog";
import { readValue } from "../data/query";
import type { Spool } from "../data/spools";
import { datasheet } from "../filament-page/datasheet";
import { filamentResource } from "./color-picker";
import { problem, spoolId } from "./markup";

class SpoolDatasheet extends LitElement {
  static override properties = { spool: { attribute: false } };
  declare spool: Spool;
  private readonly page = new ResourceController<FilamentPage | null>(this);
  private readonly headingId = spoolId();
  private filamentId: string | undefined;

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate() {
    const id = this.spool.custom ? undefined : this.spool.filament?.id || undefined;
    if (this.filamentId === id) return;
    this.filamentId = id;
    this.page.use(id ? runtimeFor(this.ownerDocument) : undefined, id ? filamentResource(id) : undefined);
  }

  protected override render() {
    const filament = this.spool.filament;
    if (!filament) return nothing;
    const { value, error } = readValue(this.page.value);
    return html`${error && value ? problem("The catalog sheet links may be out of date.") : nothing}
      ${datasheet(
        {
          brand: { name: filament.brand },
          datasheet: this.spool.datasheet,
          data_sheet_url: value?.filament.data_sheet_url ?? null,
          safety_sheet_url: value?.filament.safety_sheet_url ?? null,
        },
        "filament-spool-detail",
        this.headingId,
      )}`;
  }
}

customElements.define("filament-detail-datasheet", SpoolDatasheet);

export function spoolDatasheet(spool: Spool) {
  return html`<filament-detail-datasheet .spool=${spool}></filament-detail-datasheet>`;
}
