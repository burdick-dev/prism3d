import type { Group, ListedSpool } from "../data/spools";
import { publication } from "../publication";

export function yourSpools(filament: string, heading: string, color?: string) {
  return publication("filament-your-spools", (node) => {
    node.setAttribute("filament-id", filament);
    node.setAttribute("heading", heading);
    if (color === undefined) node.removeAttribute("color-id");
    else node.setAttribute("color-id", color);
  });
}

/** Your spools of a filament, or of one of its colors when one was selected. */
export function spoolsOf(groups: readonly Group[], filament: string, color?: string): ListedSpool[] {
  return groups
    .filter((group) => group.filament?.id === filament)
    .flatMap((group) => group.spools)
    .filter((spool) => color === undefined || spool.color?.id === color);
}
