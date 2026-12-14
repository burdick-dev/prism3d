import { counted } from "../data/format";
import {
  type Differing,
  type Draft,
  filamentName,
  type ImportFilament,
  keyed,
  type Preview,
  put,
  swatchOf,
} from "../data/import";
import { Swatch } from "../swatch";

type Change = (next: Partial<Draft>) => void;

const labels: Record<string, string> = {
  hex: "Hex",
  td: "TD",
  material: "Material",
  nozzle_temp: "Nozzle",
  bed_temp: "Bed",
  diameter_mm: "Diameter",
  net_weight_grams: "Net weight",
  empty_spool_weight_grams: "Empty spool weight",
  density: "Density",
};

/**
 * Values that differ (Figma 332:3162): spools of one filament in the file that disagree on a
 * value, each value with how many spools have it; the most common is chosen for you.
 */
export function Differences({ preview, draft, change }: { preview: Preview; draft: Draft; change: Change }) {
  const listed = preview.differences.flatMap((difference) => {
    const filament = preview.filaments.find((each) => each.key === difference.filament);
    return filament ? [{ filament, values: difference.values }] : [];
  });
  const spools = listed.reduce((sum, { filament }) => sum + filament.spools, 0);
  const choose = (key: string, field: string, index: number) =>
    change({ differences: put(draft.differences, key, put(draft.differences[key] ?? keyed([]), field, index)) });
  return (
    <section className="import-card" aria-labelledby="import-differ">
      <div className="import-card-title">
        <h2 id="import-differ">Values that differ</h2>
        <small>
          {counted(listed.length, "filament", "filaments")} · {counted(spools, "spool", "spools")}
        </small>
      </div>
      <small>
        Spools of the same filament disagree on these values. Choose the value for each. The most common one is chosen
        for you; a lone odd value is often a typo.
      </small>
      {listed.map(({ filament, values }, index) => (
        <div key={filament.key} className={index > 0 ? "import-differ divided" : "import-differ"}>
          <div className="import-row">
            <Swatch {...swatchOf(filament)} size={20} />
            <div className="import-row-name">
              <strong>{filamentName(filament)}</strong>
              <small>
                {counted(filament.spools, "spool", "spools")} · {keptAs(filament, draft)}
              </small>
            </div>
          </div>
          {values.map((value) => (
            <Value
              key={value.field}
              filament={filament}
              value={value}
              chosen={draft.differences[filament.key]?.[value.field]}
              choose={(at) => choose(filament.key, value.field, at)}
            />
          ))}
        </div>
      ))}
      <small>
        Values that only some spools have are kept on those spools. Price, seller and spool type are each spool’s own,
        so they aren’t asked about.
      </small>
    </section>
  );
}

/** How the filament comes in, as chosen on this step so far. */
function keptAs(filament: ImportFilament, draft: Draft): string {
  const chosen = draft.filaments[filament.key];
  const custom = chosen === "custom" || (chosen === undefined && filament.match.kind !== "matched");
  return custom ? "kept as a custom spool" : "matched to the catalog";
}

type ValueProps = {
  filament: ImportFilament;
  value: Differing;
  chosen: number | undefined;
  choose: (at: number) => void;
};

function Value({ filament, value, chosen, choose }: ValueProps) {
  const label = labels[value.field] ?? value.field;
  const picked = chosen ?? value.choices.findIndex((choice) => choice.preselected);
  return (
    <div className="import-value" role="radiogroup" aria-label={`${label} for ${filamentName(filament)}`}>
      <strong>{label}</strong>
      <div>
        {value.choices.map((choice, index) => (
          <label key={String(choice.value)}>
            <input
              type="radio"
              name={`${filament.key} ${value.field}`}
              checked={picked === index}
              onChange={() => choose(index)}
            />
            <span>{choice.value}</span>
            <small>
              on {counted(choice.spools, "spool", "spools")}
              {choice.spools === 1 ? ` · code ${choice.source_ids[0]}` : ""}
            </small>
          </label>
        ))}
      </div>
    </div>
  );
}
