import { html, nothing } from "lit";
import type { Target } from "../data/assignment";
import type { Chip, PlaceCard } from "../data/places";
import {
  amsDetail,
  detachedSummary,
  manualHolder,
  noPosition,
  noteAt,
  type Position,
  type PrinterGroup,
  positionsOf,
  printerSummary,
  slotState,
} from "../data/printer-places";
import { stockChange } from "../frame";
import { link } from "../link";
import { placeClimate } from "./climate";
import { placeHead, placeHref } from "./place-card";
import { chips, spoolChip } from "./place-grid";
import { slotContents } from "./slot-contents";

const PRINTERS_NOTE =
  "Swatch, material and % come from the printer. Name, code and grams come from your inventory, once a spool is assigned. A reported color is not an assignment.";

type Cell = {
  label: string;
  name: string;
  href?: string;
  spools: Chip[];
  place?: PlaceCard;
  position?: number | null;
};
type Assign = ((target: Target) => void) | undefined;

function cell({ label, name, href, spools, place, position = null }: Cell, assign: Assign) {
  const choose = place && assign ? () => assign({ place, position }) : undefined;
  const note = place && noteAt(place, position);
  const state = place && slotState(place, position);
  return html`<section class="filament-places-spot place-spot" aria-label=${name}>
    <h4 class="filament-places-spot-label filament-places-printer-label place-spot-label">
      ${href ? link(href, label, { className: "filament-places-holder-link" }) : label}
      ${state ? html`<span class=${state === "Mismatch" ? "filament-places-slot-warning slot-warning" : ""}>${state}</span>` : nothing}
    </h4>
    ${href && place ? placeClimate(place.code) : nothing}
    ${place ? slotContents({ place, position, name, spools, choose }) : chips(spools)}
    ${note ? html`<p class="filament-places-note place-note">${note}</p>` : nothing}
  </section>`;
}

function positions(place: PlaceCard, cells: Position[], assign: Assign) {
  const loose = noPosition(place);
  return html`<div class="filament-places-printer-cells printer-cells">
    ${cells.map(({ position, spools }) =>
      cell(
        {
          label: `Position ${position}`,
          name: `${place.name}, position ${position}`,
          spools,
          place,
          position,
        },
        assign,
      ),
    )}
    </div>
    ${
      loose.length
        ? cell({ label: "No position yet", name: `${place.name}, no position yet`, spools: loose }, assign)
        : nothing
    }`;
}

function amsBox(place: PlaceCard, assign: Assign) {
  const detail = amsDetail(place);
  return html`<section class="filament-places-printer-box printer-box" aria-label=${place.name}>
    <header class="filament-places-printer-head printer-box-head">${link(placeHref(place.code), place.name, {
      className: "filament-places-printer-link",
    })}
      ${detail ? html`<small class="filament-places-printer-detail">${detail}</small>` : nothing}
    </header>
    ${placeClimate(place.code)}
    ${positions(place, positionsOf(place), assign)}
  </section>`;
}

function holders(places: PlaceCard[], boxed: boolean, assign: Assign) {
  if (!places.length) return nothing;
  const cells = html`<div class=${`filament-places-printer-cells printer-cells${places.length === 1 ? " one" : ""}`}>
    ${places.map((holder) =>
      cell(
        {
          label: holder.label ?? holder.name,
          name: holder.name,
          href: placeHref(holder.code),
          spools: holder.spools,
          place: holder,
        },
        assign,
      ),
    )}
  </div>`;
  return boxed ? html`<div class="filament-places-printer-box printer-box">${cells}</div>` : cells;
}

function printerCard(group: PrinterGroup, assign: Assign) {
  return html`<section class="filament-places-card place-card printer" aria-label=${group.printer.name}>
    ${placeHead(group.printer.name, printerSummary(group))}
    ${group.units.map((unit) => amsBox(unit, assign))}
    ${holders(group.holders, group.units.length > 0, assign)}
  </section>`;
}

function formerHolder(place: PlaceCard, canMove: boolean, move: (chip: Chip) => void) {
  return html`
    ${place.spools.map(
      (chip) => html`<div class="filament-places-chips place-chips">${spoolChip(chip)}
      ${
        canMove
          ? stockChange(html`<button type="button" class="text-link" aria-label=${`Move to printer… ${chip.code}`}
        @click=${() => move(chip)}>Move to printer…</button>`)
          : nothing
      }
    </div>`,
    )}
    <p class="filament-places-note place-note">
      This holder is no longer connected. Spools stay here until you move them, even if another printer has the same name.
    </p>`;
}

type Actions = {
  assign: Assign;
  rename: (place: PlaceCard) => void;
  move: (place: PlaceCard, chip: Chip) => void;
};

function detachedCard(place: PlaceCard, manual: PlaceCard[], { assign, rename, move }: Actions) {
  const ams = place.kind === "ams";
  const links = ams
    ? html`<p class="filament-places-links place-links">${stockChange(html`<button type="button" class="filament-places-link text-link"
    aria-label=${`Rename ${place.name}`} @click=${() => rename(place)}>Rename</button>`)}</p>`
    : undefined;
  return html`<section class="filament-places-card place-card printer" aria-label=${place.name}>
    ${placeHead(place.name, detachedSummary(place), placeHref(place.code), links)}
    ${placeClimate(place.code)}
    ${
      ams
        ? positions(place, positionsOf(place, false), assign)
        : formerHolder(place, manual.length > 0, (chip) => move(place, chip))
    }
  </section>`;
}

export function printersColumn(printers: PrinterGroup[], detached: PlaceCard[], narrow: boolean, actions: Actions) {
  const manual = printers.flatMap((group) => group.holders.filter(manualHolder));
  return html`<div class="filament-places-column places-column">
    <h2 class="filament-places-label places-label">Printers</h2>
    ${printers.map((group) => printerCard(group, actions.assign))}
    ${detached.map((place) => detachedCard(place, manual, actions))}
    ${narrow ? nothing : html`<p class="filament-places-note place-note">${PRINTERS_NOTE}</p>`}
  </div>`;
}
