export const ADD_SPOOL = "/filament/spools/new";

/** Keep the printer's slot when a different color has been chosen in the catalog. */
export function addSpoolHref(filament: string, color: string, from = ""): string {
  if (!from) return `${ADD_SPOOL}?${new URLSearchParams({ filament, color })}`;
  const slot = new URLSearchParams(from);
  slot.set("chosen_filament", filament);
  slot.set("chosen_color", color);
  return `${ADD_SPOOL}?${slot}`;
}
