import { html, nothing } from "lit";
import { chip } from "../catalog/presentation";
import { outOfStock, type SpoolFilters } from "../data/spool-filters";
import type { Counts } from "../data/spools";
import { capabilities } from "../host";
import { type Change, everySpool, showsEverySpool } from "./counts";

type Choice = {
  label: string;
  short?: string;
  count: keyof Counts;
  on: boolean;
  pick: Partial<SpoolFilters>;
  wide?: boolean;
};

const choices = (filters: SpoolFilters): Choice[] => [
  { label: "Spools", count: "spools", on: showsEverySpool(filters), pick: everySpool },
  {
    label: "In printers",
    count: "in_printers",
    on: !outOfStock(filters) && filters.in === "printers",
    pick: { in: "printers", low: false, used: false, ordered: false },
    wide: true,
  },
  {
    label: "In dryers",
    count: "drying",
    on: !outOfStock(filters) && filters.in === "dryers",
    pick: { in: "dryers", low: false, used: false, ordered: false },
    wide: true,
  },
  {
    label: "Running low",
    short: "Low",
    count: "running_low",
    on: !outOfStock(filters) && filters.low,
    pick: { low: true, used: false, ordered: false, in: null },
  },
  {
    label: "Used up",
    count: "used_up",
    on: filters.used,
    pick: { ...everySpool, used: true, place: null },
  },
  {
    label: "On order",
    count: "on_order",
    on: filters.ordered,
    pick: { ...everySpool, ordered: true, place: null },
  },
];

export function showRow(counts: Counts, filters: SpoolFilters, narrow: boolean, change: Change) {
  const { printers } = capabilities();
  const shown = choices(filters).filter(
    (choice) => (printers || choice.count !== "in_printers") && counts[choice.count] > 0 && !(narrow && choice.wide),
  );
  return html`<div class="spool-view filament-my-spools-filter-row" role="group" aria-label="Show">
    ${narrow ? nothing : html`<span class="filament-my-spools-view-label">Show</span>`}
    ${shown.map((choice) =>
      chip(
        choice.on,
        () => change(choice.pick),
        narrow
          ? `${choice.short ?? choice.label} ${counts[choice.count]}`
          : `${choice.label} · ${counts[choice.count]}`,
      ),
    )}
  </div>`;
}
