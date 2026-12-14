// The reusable spool type each refill weight goes on (#123 step 8): one of yours, kept by its id,
// or a name typed for a new one. Nothing here renders.

import type { ReusableType } from "./import";

/** A refill weight's choice: one of your types, by id, or a name typed for a new type. */
export type RefillChoice = { id: string } | { name: string };

/**
 * Your types of one weight as their options read, with each id: the name, then the first free
 * " (2)", " (3)" on later types of the same name, so each option reads differently.
 */
export function typeLabels(types: ReusableType[]): { label: string; id: string }[] {
  const taken = new Set(types.map((type) => type.name));
  const named = new Set<string>();
  return types.map((type) => {
    const label = named.has(type.name) ? freeLabel(type.name, taken) : type.name;
    named.add(type.name);
    taken.add(label);
    return { label, id: type.id };
  });
}

/** "Name (2)", or the next number no type and no option already reads. */
function freeLabel(name: string, taken: Set<string>): string {
  let number = 2;
  while (taken.has(`${name} (${number})`)) number++;
  return `${name} (${number})`;
}

/** The preset: your first type of that weight, else no name yet. */
export const presetRefill = (types: ReusableType[]): RefillChoice => (types[0] ? { id: types[0].id } : { name: "" });

/** The choice for `text` typed or picked: one of your types when it reads as that type's option. */
export function refillOf(text: string, types: ReusableType[]): RefillChoice {
  const yours = typeLabels(types).find((type) => type.label === text);
  return yours ? { id: yours.id } : { name: text };
}

/** What the field shows for `choice`. */
export function refillText(choice: RefillChoice | undefined, types: ReusableType[]): string {
  if (!choice) return "";
  if ("name" in choice) return choice.name;
  return typeLabels(types).find((type) => type.id === choice.id)?.label ?? "";
}

/** What Import sends for `choice`: one of your types, a new name, or nothing when left blank. */
export function holderOf(choice: RefillChoice | undefined, types: ReusableType[]) {
  const picked = choice ?? { name: "" };
  const chosen = "id" in picked ? picked : refillOf(picked.name.trim(), types);
  if ("id" in chosen) return { reusable_spool_id: chosen.id };
  return chosen.name ? { name: chosen.name } : null;
}
