import { Chip } from "../catalog/filters";
import { outOfStock, type SpoolFilters } from "../data/spool-filters";
import type { Counts } from "../data/spools";
import { type Change, everySpool, showsEverySpool } from "./counts";

type Choice = {
  label: string;
  short: string;
  count: keyof Counts;
  on: boolean;
  pick: Partial<SpoolFilters>;
  /** On a phone the tiles just above are pills that read the same, so these are left to them. */
  wide?: boolean;
};

const choices = (filters: SpoolFilters): Choice[] => [
  { label: "Spools", short: "Spools", count: "spools", on: showsEverySpool(filters), pick: everySpool },
  {
    label: "In printers",
    short: "In printers",
    count: "in_printers",
    on: !outOfStock(filters) && filters.in === "printers",
    pick: { in: "printers", low: false, used: false, ordered: false },
    wide: true,
  },
  {
    label: "Drying",
    short: "Drying",
    count: "drying",
    on: !outOfStock(filters) && filters.in === "drying",
    pick: { in: "drying", low: false, used: false, ordered: false },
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
    short: "Used up",
    count: "used_up",
    on: filters.used,
    pick: { used: true, ordered: false, low: false, in: null },
  },
  {
    label: "On order",
    short: "On order",
    count: "on_order",
    on: filters.ordered,
    pick: { ordered: true, used: false, low: false, in: null },
  },
];

/**
 * What to show of the spools the search, material and brand let through, each with how many it has
 * (Figma 155:2520; shorter on a phone, 161:3002). A choice with none is left out.
 */
export function ShowRow({
  counts,
  filters,
  narrow,
  change,
}: {
  counts: Counts;
  filters: SpoolFilters;
  narrow: boolean;
  change: Change;
}) {
  const shown = choices(filters).filter((choice) => counts[choice.count] > 0 && !(narrow && choice.wide));
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row.
    <div className="spool-view" role="group" aria-label="Show">
      {narrow ? null : <span>Show</span>}
      {shown.map((choice) => (
        <Chip key={choice.count} on={choice.on} onClick={() => change(choice.pick)}>
          {narrow ? `${choice.short} ${counts[choice.count]}` : `${choice.label} · ${counts[choice.count]}`}
        </Chip>
      ))}
    </div>
  );
}
