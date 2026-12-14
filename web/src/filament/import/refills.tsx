import { counted, grams } from "../data/format";
import { type Draft, type Preview, put, weighed } from "../data/import";
import { refillOf, refillText, typeLabels } from "../data/import-refills";

type Change = (next: Partial<Draft>) => void;

/**
 * Reusable spool types (Figma 332:3130): each empty-spool weight the file's refills give, named
 * as a new type or one of yours of that weight.
 */
export function Refills({ preview, draft, change }: { preview: Preview; draft: Draft; change: Change }) {
  const weights = weighed(preview);
  if (weights.length === 0) return null;
  const refills = weights.reduce((sum, weight) => sum + weight.refills, 0);
  return (
    <section className="import-card" aria-labelledby="import-refills">
      <div className="import-card-title">
        <h2 id="import-refills">Reusable spool types</h2>
        <small>{counted(refills, "refill", "refills")}</small>
      </div>
      <small>
        These refills came with an empty-spool weight. Name each weight as a reusable spool type, or pick a type you
        already have.
      </small>
      {weights.map((weight) => {
        const list = `import-types-${weight.empty_grams}`;
        return (
          <div key={weight.empty_grams} className="import-refill">
            <div className="import-row-name">
              <strong>{grams(weight.empty_grams)}</strong>
              <small>{counted(weight.refills, "refill", "refills")}</small>
            </div>
            <input
              aria-label={`Spool type for ${grams(weight.empty_grams)}`}
              placeholder="Name this type"
              list={weight.reusable_spools.length > 0 ? list : undefined}
              value={refillText(draft.refills[weight.empty_grams], weight.reusable_spools)}
              onChange={(event) =>
                change({
                  refills: put(
                    draft.refills,
                    `${weight.empty_grams}`,
                    refillOf(event.target.value, weight.reusable_spools),
                  ),
                })
              }
            />
            {weight.reusable_spools.length > 0 ? (
              <datalist id={list}>
                {typeLabels(weight.reusable_spools).map((type) => (
                  <option key={type.id} value={type.label} />
                ))}
              </datalist>
            ) : null}
          </div>
        );
      })}
    </section>
  );
}
