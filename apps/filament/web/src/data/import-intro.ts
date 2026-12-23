// The line under the import's heading on each step (#123 step 8). Nothing here renders.

import { counted } from "./format";
import { type Preview, sourceNames } from "./import";

export const FIRST =
  "Bring your spools over from a Spoolman or 3D Filament Profiles export file. Nothing is saved until you press Import on the last step.";

const are = (one: boolean) => (one ? "is" : "are");

/** What step 2 asks for: filaments to choose, values that differ, and refills to name. */
function asksOf(preview: Preview): string[] {
  const other = preview.summary.to_match_filaments;
  const differ = preview.differences.length;
  return [
    other > 0 ? `Choose for the other ${other}` : "",
    differ > 0 ? `confirm ${counted(differ, "filament", "filaments")} whose spools differ` : "",
    preview.refills.some((refill) => refill.empty_grams !== null) ? "name the refills’ spool types" : "",
  ].filter(Boolean);
}

/** "A, b, and c.", with its first letter upper case, or "" for none. */
function sentenceOf(parts: string[]): string {
  if (parts.length === 0) return "";
  const last = parts.length > 1 ? `, and ${parts[parts.length - 1]}` : "";
  const sentence = parts.slice(0, Math.max(parts.length - 1, 1)).join(", ") + last;
  return `${sentence.charAt(0).toUpperCase()}${sentence.slice(1)}.`;
}

function filamentsIntro(name: string, preview: Preview): string {
  const { matched_filaments: matched, to_match_filaments: other } = preview.summary;
  const total = `${name} · ${matched} of ${counted(matched + other, "filament", "filaments")} matched the catalog.`;
  const asks = sentenceOf(asksOf(preview));
  return asks ? `${total} ${asks}` : total;
}

function placesIntro(_name: string, preview: Preview): string {
  const stored = preview.places.locations.filter((location) => location.kind !== "on_printer");
  const count = (kind: string) => stored.filter((location) => location.kind === kind).length;
  const yours = count("yours");
  const close = count("close");
  const fresh = count("new");
  return (
    `${counted(stored.length, "location", "locations")} in the file. ${yours} ${yours === 1 ? "matches" : "match"} ` +
    `one of your places, ${close} ${are(close === 1)} close, and ${fresh} ${are(fresh === 1)} new.`
  );
}

function checkIntro(name: string, preview: Preview): string {
  const here = preview.summary.already_here;
  const is = are(here === 1);
  const skipped = here > 0 ? ` ${here} ${is} already here and ${is} skipped.` : "";
  return `${name} from ${sourceNames[preview.file.source]}: ${counted(preview.file.spools, "spool", "spools")}.${skipped}`;
}

const intros = [filamentsIntro, placesIntro, checkIntro];

/** The line under the heading on `step`, once the file is previewed. */
export function introOf(step: number, name: string, preview: Preview | null): string {
  if (step === 1 || !preview) return FIRST;
  return intros[step - 2]?.(name, preview) ?? FIRST;
}
