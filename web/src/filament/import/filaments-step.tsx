import { useState } from "react";
import { Chip } from "../catalog/filters";
import { counted } from "../data/format";
import {
  colorName,
  type Draft,
  filamentName,
  type ImportFilament,
  type Match,
  type Preview,
  put,
  swatchOf,
} from "../data/import";
import { ProductName } from "../frame";
import { Swatch } from "../swatch";
import { Differences } from "./differences";
import { Refills } from "./refills";

type Change = (next: Partial<Draft>) => void;
type Props = { preview: Preview; draft: Draft; change: Change };
type Asked = Exclude<Match["kind"], "matched">;

/** How many filaments show before Show all. */
const FIRST = 5;

const filters: { kind: Asked | null; label: string }[] = [
  { kind: null, label: "All" },
  { kind: "choose", label: "Choose a match" },
  { kind: "filament_only", label: "Color not in the catalog" },
  { kind: "not_in_catalog", label: "Not in the catalog" },
];

/** Step 2, Filaments (Figma 332:3041): filaments to check, values that differ, and refills. */
export function FilamentsStep({ preview, draft, change }: Props) {
  const asked = preview.filaments.filter((filament) => filament.match.kind !== "matched");
  return (
    <>
      {asked.length > 0 ? <ToCheck asked={asked} draft={draft} change={change} /> : null}
      {preview.differences.length > 0 ? <Differences preview={preview} draft={draft} change={change} /> : null}
      <Refills preview={preview} draft={draft} change={change} />
    </>
  );
}

/** The filaments asked about for `kind` of reason, or all of them. */
const ofKind = (asked: ImportFilament[], kind: Asked | null) =>
  asked.filter((filament) => kind === null || filament.match.kind === kind);

function ToCheck({ asked, draft, change }: { asked: ImportFilament[]; draft: Draft; change: Change }) {
  const [kind, setKind] = useState<Asked | null>(null);
  const [all, setAll] = useState(false);
  const shown = ofKind(asked, kind);
  const spools = asked.reduce((sum, filament) => sum + filament.spools, 0);
  const choose = (key: string, choice: string) => change({ filaments: put(draft.filaments, key, choice) });
  return (
    <section className="import-card" aria-labelledby="import-check">
      <div className="import-card-title">
        <h2 id="import-check">Filaments to check</h2>
        <small>
          {counted(asked.length, "filament", "filaments")} · {counted(spools, "spool", "spools")}
        </small>
      </div>
      {/* biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row. */}
      <div className="import-chips" role="group" aria-label="Show">
        {filters.map((filter) => (
          <Chip key={filter.label} on={kind === filter.kind} onClick={() => setKind(filter.kind)}>
            {filter.label}
          </Chip>
        ))}
      </div>
      <ul className="import-rows">
        {(all ? shown : shown.slice(0, FIRST)).map((filament) => (
          <FilamentRow key={filament.key} filament={filament} chosen={draft.filaments[filament.key]} choose={choose} />
        ))}
      </ul>
      <div className="import-foot">
        <small>
          A custom spool keeps what the file says, and starts from the catalog filament when there is one. When the
          catalog gains its color, <ProductName /> suggests linking it.
        </small>
        {!all && shown.length > FIRST ? (
          <button type="button" className="import-link" onClick={() => setAll(true)}>
            Show all {shown.length} →
          </button>
        ) : null}
      </div>
    </section>
  );
}

/** Why a filament is asked about. */
function why(match: Match): string {
  if (match.kind === "choose") return `${counted(match.colors.length, "close match", "close matches")} in the catalog`;
  if (match.kind === "filament_only") return "the filament is in the catalog, this color isn’t";
  return "not in the catalog";
}

/** The catalog's close matches to choose from, if any. */
const colorsOf = (match: Match) => (match.kind === "choose" ? match.colors : []);

type RowProps = { filament: ImportFilament; chosen: string | undefined; choose: (key: string, choice: string) => void };

function FilamentRow({ filament, chosen, choose }: RowProps) {
  const name = filamentName(filament);
  const colors = colorsOf(filament.match);
  const asking = colors.length > 0;
  return (
    <li className="import-row">
      <Swatch {...swatchOf(filament)} size={20} />
      <div className="import-row-name">
        <strong>{name}</strong>
        <small>
          {counted(filament.spools, "spool", "spools")} · {why(filament.match)}
        </small>
      </div>
      <select
        aria-label={`Choice for ${name}`}
        value={chosen ?? (asking ? "" : "custom")}
        onChange={(event) => choose(filament.key, event.target.value)}
      >
        {asking ? (
          <option value="" disabled>
            Choose a match
          </option>
        ) : null}
        {colors.map((color) => (
          <option key={color.id} value={color.id}>
            {colorName(color)}
          </option>
        ))}
        <option value="custom">Keep as a custom spool</option>
        <option value="skip">Don’t import</option>
      </select>
    </li>
  );
}
