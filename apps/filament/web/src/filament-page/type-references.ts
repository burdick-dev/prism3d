import { html, nothing } from "lit";
import type { Filament } from "../data/catalog";
import type { TypeProperty, TypeValue } from "../data/filament-type";
import { NONE, rangeOf } from "../data/format";
import { measurementUnit, propertyName } from "./measurements";
import { typeSource } from "./type-source";
import { type FromType, fromTypeOf } from "./typed";

/** Only these published type values describe the plastic itself, not printing settings. */
const properties = [
  { property: "density", unit: "g/cm³" },
  { property: "glass_transition", unit: "°C" },
  { property: "melting_temperature", unit: "°C" },
] as const satisfies readonly { property: TypeProperty; unit: string }[];

type MaterialProperty = (typeof properties)[number];
type CatalogMaterial = Pick<Filament, "datasheet" | "density" | "type">;

export type Reference = { label: string; value: string; source: FromType };

function sourced(value: TypeValue): boolean {
  return value.source === "table" ? Boolean(value.url) : value.count !== null && value.count > 0;
}

function hasProductResult(filament: CatalogMaterial, { property, unit }: MaterialProperty): boolean {
  if (property === "density" && filament.density !== null) return true;
  // The catalog's density and thermal properties are independent of test-piece orientation.
  return filament.datasheet.some((result) => result.property === property && measurementUnit(result.unit) === unit);
}

export function referencesOf(filament: CatalogMaterial): Reference[] {
  const references: Reference[] = [];
  for (const entry of properties) {
    const { property, unit } = entry;
    const typeValue = filament.type?.values[property];
    if (!typeValue || !sourced(typeValue) || hasProductResult(filament, entry)) continue;
    const value = rangeOf(typeValue.default, unit);
    if (value !== NONE) references.push({ label: propertyName(property), value, source: fromTypeOf(typeValue) });
  }
  return references;
}

export function typeReferences(references: readonly Reference[], scope: string, id: string) {
  if (!references.length) return nothing;
  return html`<section class=${`${scope}-type-references`} aria-labelledby=${id} aria-describedby=${`${id}-about`}>
    <h3 class=${`${scope}-type-references-title`} id=${id}>Material type references</h3>
    <p class=${`${scope}-type-references-note`} id=${`${id}-about`}>
      Not measured on this filament. Shown only where this filament has no comparable result.
    </p>
    <dl class=${`${scope}-type-references-list`}>
      ${references.map(
        ({ label, value, source }) => html`<div class=${`${scope}-type-reference`}>
          <dt>${label}</dt>
          <dd class=${`${scope}-type-reference-value`}>${value}</dd>
          <dd class=${`${scope}-type-reference-source`}>${typeSource(source, scope)}</dd>
        </div>`,
      )}
    </dl>
  </section>`;
}
