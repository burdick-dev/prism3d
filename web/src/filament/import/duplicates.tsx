import { counted } from "../data/format";
import { type Draft, type Duplicate, filamentName, type Preview } from "../data/import";
import { duplicatesShown } from "../data/import-tally";
import { Tick } from "./tick";

type Change = (next: Partial<Draft>) => void;

/**
 * Likely duplicates (Figma 336:3163): spools in the file like ones you added by hand, the same
 * color and weight. Each is ticked to import; an unticked one is skipped. When used-up spools are
 * left out, so are used-up ones here.
 */
export function Duplicates({ preview, draft, change }: { preview: Preview; draft: Draft; change: Change }) {
  const duplicates = duplicatesShown(preview, draft);
  if (duplicates.length === 0) return null;
  const ticked = duplicates.filter((duplicate) => !draft.skip.includes(duplicate.source_id)).length;
  const tick = (id: string, on: boolean) =>
    change({ skip: on ? draft.skip.filter((skipped) => skipped !== id) : [...draft.skip, id] });
  return (
    <section className="import-card import-here" aria-labelledby="import-duplicates">
      <div className="import-card-title">
        <h2 id="import-duplicates">Likely duplicates</h2>
        <small>{counted(ticked, "spool", "spools")} · ticked to import</small>
      </div>
      <p className="import-lead">
        These look like spools you added by hand: the same color and weight. Untick any that is already one of yours,
        and it is skipped.
      </p>
      {duplicates.map((duplicate) => {
        const filament = preview.filaments.find((each) => each.source_ids.includes(duplicate.source_id));
        const name = [filament ? filamentName(filament) : null, `code ${duplicate.source_id}`]
          .filter(Boolean)
          .join(" · ");
        return (
          <div key={duplicate.source_id} className="import-place">
            <div className="import-row-name">
              <strong>{name}</strong>
              <small>{looksLike(duplicate)}</small>
            </div>
            <Tick
              word="Import"
              name={`Import ${name}`}
              checked={!draft.skip.includes(duplicate.source_id)}
              onChange={(on) => tick(duplicate.source_id, on)}
            />
          </div>
        );
      })}
    </section>
  );
}

/** "Looks like your K7Q2M, B3XR9: same color, 1000 g", or each code with its own weight when they differ. */
function looksLike({ yours }: Duplicate): string {
  const [first] = yours;
  if (first && yours.every((spool) => spool.grams === first.grams)) {
    return `Looks like your ${yours.map((spool) => spool.code).join(", ")}: same color, ${first.grams} g`;
  }
  return `Looks like your ${yours.map((spool) => `${spool.code} (${spool.grams} g)`).join(", ")}: same color`;
}
