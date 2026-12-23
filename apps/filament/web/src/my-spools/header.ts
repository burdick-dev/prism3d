import { html, nothing } from "lit";
import { ADD_SPOOL } from "../add-spool/address";
import { isIngress } from "../app-path";
import { catalogAddress } from "../data/remembered-search";
import { CUSTOM_SPOOL } from "../data/spool-details";
import { stockChange } from "../frame";
import { signInHere } from "../host";
import { link } from "../link";

const IMPORT_SPOOLS = "/filament/import";

export function inventoryHeader(guestView: boolean, narrow: boolean) {
  return html`<header class="filament-header spools-header filament-my-spools-heading">
    <div><h1 class="filament-my-spools-page-title" tabindex="-1">Filament</h1>
      ${
        guestView
          ? html`<p class="filament-my-spools-heading-note">Viewing as a guest. You can look through spools and places, but not change them.</p>`
          : narrow
            ? nothing
            : html`<p class="filament-my-spools-heading-note">Your spools, where they are, and how much is left.</p>`
      }
    </div>
    ${inventoryActions(guestView, narrow)}
  </header>`;
}

function inventoryActions(guestView: boolean, narrow: boolean) {
  if (guestView)
    return isIngress()
      ? nothing
      : html`<a class="pill secondary filament-my-spools-sign-in" href=${signInHere()}>Sign in</a>`;
  return stockChange(html`<div class="spools-actions filament-my-spools-actions">
    ${narrow ? nothing : link(IMPORT_SPOOLS, "Import spools", { className: "pill secondary" })}
    ${link(ADD_SPOOL, narrow ? "+ Add" : "Add a spool", { className: "pill primary" })}
  </div>`);
}

export function firstRun(id: string) {
  return html`<section class="card spool-start filament-my-spools-start" aria-labelledby=${id}>
    <h2 class="filament-my-spools-start-title" id=${id}>Start your filament inventory</h2>
    <p>Add your first spool from the catalog, import a list you already keep, or add one by hand. You can set up
      shelves and dryers later in Places.</p>
    ${link(catalogAddress(), "Browse catalog", { className: "filament-my-spools-start-link" })}
    ${link(IMPORT_SPOOLS, "Import spools", { className: "filament-my-spools-start-link" })}
    ${link(CUSTOM_SPOOL, "Add a custom spool", { className: "filament-my-spools-start-link" })}
  </section>`;
}
