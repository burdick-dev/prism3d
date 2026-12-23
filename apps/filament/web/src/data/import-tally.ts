// The counts the import's last step shows, as the person's choices so far leave them. Nothing
// here renders.

import { counted } from "./format";
import type { Draft, ImportFilament, Preview } from "./import";

export type Tile = { label: string; count: number; detail: string };

/**
 * Spools the import adds: the file's, less those already here, likely duplicates unticked, those
 * of filaments chosen not to import and, when left out, the used-up ones, each spool left out once.
 */
export function importing(preview: Preview, draft: Pick<Draft, "usedUp" | "skip" | "filaments">): number {
  const here = preview.already_here.map((spool) => spool.source_id);
  const usedUp = draft.usedUp ? [] : preview.file.used_up_ids;
  const unwanted = preview.filaments
    .filter((filament) => draft.filaments[filament.key] === "skip")
    .flatMap((filament) => filament.source_ids);
  return preview.file.spools - new Set([...here, ...draft.skip, ...usedUp, ...unwanted]).size;
}

/** The likely duplicates the import would add: used-up ones only when used-up spools come in. */
export const duplicatesShown = (preview: Preview, draft: Pick<Draft, "usedUp">) =>
  preview.likely_duplicates.filter(
    (duplicate) => draft.usedUp || !preview.file.used_up_ids.includes(duplicate.source_id),
  );

/** Whether a filament comes in as a catalog color: matched by the file, or a color chosen for it. */
function matched(filament: ImportFilament, draft: Draft): boolean {
  const chosen = draft.filaments[filament.key];
  return filament.match.kind === "matched" || (chosen !== undefined && chosen !== "custom");
}

const spools = (filaments: ImportFilament[]) => filaments.reduce((sum, filament) => sum + filament.spools, 0);

/** Step 4's tiles: filaments matched and to match, places, and spools already here. */
export function tiles(preview: Preview, draft: Draft): Tile[] {
  const wanted = preview.filaments.filter((filament) => draft.filaments[filament.key] !== "skip");
  const catalog = wanted.filter((filament) => matched(filament, draft));
  const other = wanted.filter((filament) => !matched(filament, draft));
  const places = preview.places.locations.filter((location) => location.kind !== "on_printer").length;
  const creating = Object.values(draft.places).filter((choice) => "create" in choice).length;
  const here = preview.summary.already_here;
  return [
    { label: "Matched to the catalog", count: catalog.length, detail: counted(spools(catalog), "spool", "spools") },
    { label: "Filaments to match", count: other.length, detail: counted(spools(other), "spool", "spools") },
    { label: "Places", count: places, detail: `${preview.summary.places_to_check} to check · ${creating} to create` },
    { label: "Already here", count: here, detail: `${here === 1 ? "spool" : "spools"} · skipped` },
  ];
}
