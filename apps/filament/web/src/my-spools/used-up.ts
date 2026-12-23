import { html, nothing } from "lit";
import { day, money } from "../data/format";
import type { UsedUpSpool } from "../data/spool-changes";
import { listFiltered, type SpoolFilters } from "../data/spool-filters";
import { swatch } from "../swatch";
import { banner } from "../ui";
import { spoolTitle } from "./group";

const reasons: Readonly<Record<string, string>> = { given_away: "given away", damaged: "damaged", other: "archived" };

export function usedUpLine(spool: UsedUpSpool, narrow: boolean): string {
  const date = day(spool.archived_at).replace(/, \d{4}$/, "");
  const how = spool.reason ? reasons[spool.reason] : "used up";
  const parts = [
    spool.filament ? `${spool.filament.brand} ${spool.filament.name}` : "Not in the catalog",
    narrow && !spool.reason ? date : `${how} ${date}`,
  ];
  if (spool.price !== null && spool.currency) parts.push(money(spool.price, spool.currency));
  return parts.join(" · ");
}

type UsedUp = {
  narrow: boolean;
  spools: UsedUpSpool[] | null;
  error: string | null;
  filters: SpoolFilters;
  id: string;
};

export const loadingSpools = () => html`<p class="quiet" role="status" aria-live="polite">Loading…</p>`;

export function usedUp({ narrow, spools: all, error, filters, id }: UsedUp) {
  const warning = error
    ? banner(all ? `${error} The list shown may be out of date.` : error, "used_up_unread")
    : nothing;
  if (!all) return error ? warning : loadingSpools();
  const spools = listFiltered(all, filters);
  return html`${warning}<section class="used-up filament-my-spools-past-stock" aria-labelledby=${id}>
    <header class="filament-my-spools-past-head">
      <h2 id=${id} class="filament-my-spools-past-title">Used up</h2>
      ${narrow ? nothing : html`<p class="filament-my-spools-spool-note">Archived spools, newest first</p>`}
    </header>
    ${!all.length ? html`<p class="quiet">No spool is used up yet.</p>` : nothing}
    ${all.length > 0 && !spools.length ? html`<p class="quiet">No spool matches. Try another search.</p>` : nothing}
    <ul class="filament-my-spools-past-list">${spools.map(
      (spool) => html`<li class="filament-my-spools-used-row">
      ${swatch({ hex: spool.color?.hex ?? null, hexes: spool.color?.hexes, size: 20 })}
      <div class="spool-name filament-my-spools-spool-name">
        ${spoolTitle(spool.color?.name ?? "Unknown color", spool.code, "filament-my-spools")}
        <p class="filament-my-spools-spool-meta">${usedUpLine(spool, narrow)}</p>
      </div>
    </li>`,
    )}</ul>
    <p class="used-up-note filament-my-spools-spool-note">${
      narrow
        ? "Kept with their prints and what you paid."
        : "Used-up spools are kept with their prints and what you paid."
    }</p>
  </section>`;
}
