import { html, nothing } from "lit";
import { colorHref } from "../data/catalog";
import { weight } from "../data/format";
import { navigate } from "../data/location";
import { likeHref } from "../data/spool-details";
import type { Spool } from "../data/spools";
import { link } from "../link";
import { materialName } from "../material";
import { swatch } from "../swatch";
import { receiveLink, spoolStatus } from "./status";

function metaParts(spool: Spool, narrow: boolean): string[] {
  const filament = spool.filament;
  if (spool.to_choose) return ["Filament to be chosen", weight(spool.starting_grams)];
  if (!filament) return ["Its color has left the Open Filament Database."];
  const parts = [...(spool.custom ? ["Custom spool"] : []), `${filament.brand} ${filament.name}`];
  if (!narrow) {
    parts.push(materialName(filament.material));
    if (filament.diameters.length) parts.push(`${filament.diameters.join(" / ")} mm`);
  }
  const hex = spool.color?.hex;
  if (hex) parts.push(`#${hex.replace(/^#/, "").toUpperCase()}`);
  const td = spool.color?.transmission_distance;
  if (td != null) parts.push(`TD ${td}`);
  return parts;
}

export const meta = (spool: Spool, narrow: boolean) => metaParts(spool, narrow).join(" · ");

function metaLine(spool: Spool, narrow: boolean) {
  const [name, ...rest] = metaParts(spool, narrow);
  if (spool.custom || !spool.filament || !spool.color?.id || name === undefined) return meta(spool, narrow);
  return html`${link(colorHref(spool.color.id), name)}${rest.map((part) => ` · ${part}`).join("")}`;
}

export type HeaderActions = {
  purchase: () => void;
  filament: () => void;
  catalog: () => void;
  holder: () => void;
  move: () => void;
  weigh: () => void;
  print: () => void;
};

export function moreItems(spool: Spool, actions: HeaderActions) {
  const chosen = !spool.to_choose;
  return [
    ...(chosen ? [{ label: "Add another like this", action: () => navigate(likeHref(spool.code)) }] : []),
    { label: "Edit purchase", action: actions.purchase },
    ...(chosen ? [{ label: "Edit filament", action: actions.filament }] : []),
    ...(spool.custom ? [{ label: "Link to the catalog", action: actions.catalog }] : []),
  ];
}

function quickActions(spool: Spool, moving: boolean, actions: HeaderActions) {
  if (spool.on_order) return receiveLink(spool.code);
  if (spool.archived_at) return nothing;
  const weighable = spool.holder || spool.bought_as !== "refill";
  return html`<button type="button" class="pill secondary filament-spool-detail-pill" @click=${actions.print}>Print label</button>
    <button type="button" class="pill secondary filament-spool-detail-pill" ?disabled=${moving} @click=${actions.move}>Move</button>
    <button type="button" class="pill primary filament-spool-detail-pill" @click=${weighable ? actions.weigh : actions.holder}>
      ${weighable ? "Update weight" : "Put on a reusable spool"}</button>`;
}

export function title(
  spool: Spool,
  narrow: boolean,
  moving: boolean,
  editable: boolean,
  actions: HeaderActions,
  more: unknown,
) {
  return html`<header class="spool-title filament-spool-detail-title">
    ${swatch({ hex: spool.color?.hex ?? null, hexes: spool.color?.hexes, size: narrow ? 52 : 64 })}
    <div class="filament-spool-detail-identity"><p class="spool-code filament-spool-detail-code">
      <span>Spool <data aria-label="Spool code" value=${spool.code}>${spool.code}</data></span>
      ${spoolStatus(spool)}</p>
      <h1 class="filament-spool-detail-name" tabindex="-1">${spool.color?.name ?? spool.to_choose ?? "Unknown color"}</h1>
      <p class="spool-meta filament-spool-detail-meta">${metaLine(spool, narrow)}</p>
      ${
        editable && spool.custom && !spool.removed_at
          ? html`<p class="spool-meta-link filament-spool-detail-note">
        <button type="button" class="text-link filament-spool-detail-text-link" @click=${actions.filament}>Edit filament</button> ·
        <button type="button" class="text-link filament-spool-detail-text-link" @click=${actions.catalog}>Link to the catalog</button>
      </p>`
          : nothing
      }
    </div>
    ${
      editable && !spool.removed_at
        ? html`<div class="spool-head-actions filament-spool-detail-head-actions">
      ${more}${quickActions(spool, moving, actions)}</div>`
        : nothing
    }
  </header>`;
}
