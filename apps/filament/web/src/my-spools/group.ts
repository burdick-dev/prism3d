import { html, nothing } from "lit";
import { counted, grams, weight } from "../data/format";
import { type Group, HOLDING, type ListedSpool } from "../data/spools";
import { stockChange } from "../frame";
import { capabilities } from "../host";
import { link } from "../link";
import { listedCode } from "../listed-code";
import { materialName } from "../material";
import { meter } from "../meter";
import { swatch } from "../swatch";

export function spoolGroups(groups: readonly Group[], scope: string) {
  return html`<div class=${`spool-shelf ${scope}-spool-shelf`}>
    <div class=${`spool-groups ${scope}-spool-groups`}>${groups.map((group) => spoolGroup(group, scope))}</div>
  </div>`;
}

function heading(group: Group): [string, string] {
  const filament = group.filament;
  if (filament) {
    const diameters = filament.diameters.length ? [`${filament.diameters.join(" / ")} mm`] : [];
    return [`${filament.brand} ${filament.name}`, [materialName(filament.material), ...diameters].join(" · ")];
  }
  if (group.to_choose) return ["Filament to be chosen", "AMS matching skips these until you choose their filament"];
  return ["Not in the catalog", "Their color has left the Open Filament Database"];
}

function spoolGroup(group: Group, scope: string) {
  const [name, meta] = heading(group);
  const hideMatching = !capabilities().printers && group.to_choose;
  return html`<section class=${`spool-group ${scope}-spool-group`} aria-label=${name}>
    <header class=${`${scope}-spool-group-head`}>
      <div>
        <h2 class=${`${scope}-spool-group-title`}>${name}</h2>
        ${hideMatching ? nothing : html`<p class=${`${scope}-spool-note`}>${meta}</p>`}
      </div>
      <p class=${`${scope}-spool-note`}>${counted(group.spools.length, "spool", "spools")}</p>
    </header>
    <ul class=${`${scope}-spool-list`}>${group.spools.map((spool) => spoolRow(spool, scope))}</ul>
  </section>`;
}

export function spoolRow(spool: ListedSpool, scope: string) {
  const color = spool.color?.name ?? spool.to_choose ?? "Unknown color";
  const href = `/filament/spools/${spool.code}`;
  return html`<li class=${`${scope}-spool-row`}>
    ${swatch({ hex: spool.color?.hex ?? null, hexes: spool.color?.hexes, size: 20 })}
    <div class=${`spool-name ${scope}-spool-name`}>
      ${spoolTitle(color, spool.code, scope)}
      <p class=${`${scope}-spool-meta`}>${spool.place?.path ?? HOLDING}</p>
      ${
        spool.to_choose
          ? html`<p class=${`${scope}-spool-note`}>
        ${weight(spool.starting_grams)} · ${stockChange(link(`${href}?choose`, "Choose a match →", { className: `link-chip ${scope}-spool-choose` }))}
      </p>`
          : nothing
      }
    </div>
    <div class=${`spool-left ${scope}-spool-left`}>
      <p>${grams(spool.remaining_grams)} left</p>
      ${meter(spool.remaining_grams, spool.starting_grams, spool.running_low)}
    </div>
  </li>`;
}

export function spoolTitle(name: string, code: string, scope: string, showCode = true) {
  return html`<p class=${`spool-title ${scope}-spool-title`}>
    ${link(`/filament/spools/${code}`, name, { className: `${scope}-spool-link` })}
    ${showCode ? listedCode(code) : nothing}
  </p>`;
}
