import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { counted } from "../../data/format";
import type { Shelf } from "../../data/spools";
import { spoolsOf } from "../../filament-page/your-spools";
import { spoolRow } from "../../my-spools/group";
import { shelfResource, spoolRead } from "../../my-spools/resources";
import { banner, uniqueId } from "../../ui";
import "./your-spools.css";

class FilamentYourSpools extends LitElement {
  static override properties = {
    filamentId: { attribute: "filament-id" },
    colorId: { attribute: "color-id" },
    heading: { type: String },
  };
  declare filamentId: string | undefined;
  declare colorId: string | undefined;
  declare heading: string;
  private readonly shelf = new ResourceController<Shelf>(this);
  private readonly headingId = uniqueId("your-spools");

  constructor() {
    super();
    this.heading = "Your spools";
  }

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changed: ReadonlyMap<PropertyKey, unknown>) {
    if (!this.hasUpdated || changed.has("filamentId")) {
      this.shelf.use(runtimeFor(this.ownerDocument), this.filamentId ? shelfResource : undefined);
    }
  }

  protected override render() {
    const { value, error } = spoolRead(this.shelf.value);
    const spools = value && this.filamentId ? spoolsOf(value.groups, this.filamentId, this.colorId) : [];
    return html`${error ? banner(value ? `${error} The list shown may be out of date.` : error, "spools_unread") : nothing}
      ${
        spools.length
          ? html`<section class="spool-group your-spools filament-your-spools-spool-group" aria-labelledby=${this.headingId}>
        <header class="filament-your-spools-spool-group-head">
          <h2 id=${this.headingId} class="filament-your-spools-spool-group-title">${this.heading}</h2>
          <p class="filament-your-spools-spool-note">${counted(spools.length, "spool", "spools")}</p>
        </header>
        <ul class="filament-your-spools-spool-list">
          ${spools.map((spool) => spoolRow(spool, "filament-your-spools"))}
        </ul>
      </section>`
          : nothing
      }`;
  }
}

export const element = FilamentYourSpools;
