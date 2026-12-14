import { listedText } from "../data/spool-names";
import { useShelf } from "../data/use-spools";
import type { Start } from "./custom-form";
import { FilamentCombobox } from "./filament-combobox";

const kinds: { kind: Start["kind"]; title: string; detail: string }[] = [
  {
    kind: "filament",
    title: "A catalog filament",
    detail: "Copies everything the catalog has for it. You set the color it lacks.",
  },
  {
    kind: "spool",
    title: "One of your spools",
    detail: "Copies its values, with your edits, its size and how it was bought.",
  },
  { kind: "blank", title: "Blank", detail: "For a brand or filament the catalog doesn’t have." },
];

/** Start from (Figma 298:2912): a catalog filament, one of your spools, or blank. */
export function StartFrom({
  start,
  name = null,
  onStart,
}: {
  start: Start;
  /** The chosen catalog filament's brand and name, once its values are loaded. */
  name?: string | null;
  onStart: (start: Start) => void;
}) {
  const choose = (kind: Start["kind"]) => {
    if (kind === start.kind) return;
    onStart(kind === "filament" ? { kind, id: "" } : kind === "spool" ? { kind, code: "" } : { kind });
  };
  return (
    <section className="add-card start-from" aria-labelledby="start-title">
      <h2 id="start-title">Start from</h2>
      <div className="start-kinds" role="radiogroup" aria-labelledby="start-title">
        {kinds.map((option) => (
          <label key={option.kind} className="start-kind">
            <span>
              <input
                type="radio"
                name="start"
                checked={start.kind === option.kind}
                onChange={() => choose(option.kind)}
              />
              {option.title}
            </span>
            <small>{option.detail}</small>
          </label>
        ))}
      </div>
      {start.kind === "filament" ? <FilamentCombobox chosen={start.id} name={name} onStart={onStart} /> : null}
      {start.kind === "spool" ? <SpoolChoice chosen={start.code} onStart={onStart} /> : null}
    </section>
  );
}

/** Your spools to start from. When they could not be read again, it says so: the list may be old. */
function SpoolChoice({ chosen, onStart }: { chosen: string; onStart: (start: Start) => void }) {
  const { shelf, error } = useShelf();
  const spools = (shelf?.groups ?? []).flatMap((group) =>
    group.spools.map((spool) => ({
      code: spool.code,
      name: [
        listedText(spool.color?.name, spool.code),
        group.filament && `${group.filament.brand} ${group.filament.name}`,
      ]
        .filter(Boolean)
        .join(" · "),
    })),
  );
  return (
    <>
      <label className="spool-field wide">
        <span>Your spool</span>
        <select value={chosen || ""} onChange={(event) => onStart({ kind: "spool", code: event.target.value })}>
          <option value="" disabled>
            Choose a spool
          </option>
          {spools.map((spool) => (
            <option key={spool.code} value={spool.code}>
              {spool.name}
            </option>
          ))}
        </select>
      </label>
      {error ? (
        <p className="quiet wide" role="alert">
          {error}
        </p>
      ) : null}
    </>
  );
}
