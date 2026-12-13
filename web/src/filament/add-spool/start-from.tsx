import { useEffect, useState } from "react";
import { type Card, filtersFrom, searchFilaments } from "../data/catalog";
import { useShelf } from "../data/use-spools";
import type { Start } from "./custom-form";

const kinds: { kind: Start["kind"]; title: string; detail: string }[] = [
  {
    kind: "filament",
    title: "A catalog filament",
    detail: "Copies everything the catalog has for it. You set the colour it lacks.",
  },
  {
    kind: "spool",
    title: "One of your spools",
    detail: "Copies its values, with your edits, its size and how it was bought.",
  },
  { kind: "blank", title: "Blank", detail: "For a brand or filament the catalog doesn’t have." },
];

/** How many catalog filaments a search offers. */
const OFFERED = 6;

/** Start from (Figma 298:2912): a catalog filament, one of your spools, or blank. */
export function StartFrom({ start, onStart }: { start: Start; onStart: (start: Start) => void }) {
  const choose = (kind: Start["kind"]) => {
    if (kind === start.kind) return;
    onStart(kind === "filament" ? { kind, id: "" } : kind === "spool" ? { kind, number: 0 } : { kind });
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
      {start.kind === "filament" ? <FilamentSearch chosen={start.id} onStart={onStart} /> : null}
      {start.kind === "spool" ? <SpoolChoice chosen={start.number} onStart={onStart} /> : null}
    </section>
  );
}

/** A search of the catalog's filaments; when it finds none, the way to start blank. */
function FilamentSearch({ chosen, onStart }: { chosen: string; onStart: (start: Start) => void }) {
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<Card[] | null>(null);
  useEffect(() => {
    if (!query.trim()) return setFound(null);
    let live = true;
    void searchFilaments(filtersFrom(`?${new URLSearchParams({ q: query })}`), 0).then(
      (page) => live && setFound(page.filaments.slice(0, OFFERED)),
      () => live && setFound([]),
    );
    return () => {
      live = false;
    };
  }, [query]);
  return (
    <div className="start-search">
      <label className="spool-field wide">
        <span>Catalog filament</span>
        <input
          type="search"
          placeholder="Search brands and filaments"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") event.preventDefault();
          }}
        />
      </label>
      {found?.length ? (
        <ul className="start-results">
          {found.map((card) => (
            <li key={card.id}>
              <button
                type="button"
                aria-pressed={card.id === chosen}
                onClick={() => onStart({ kind: "filament", id: card.id })}
              >
                {card.brand} {card.name} <small>{card.material}</small>
              </button>
            </li>
          ))}
        </ul>
      ) : null}
      {found?.length === 0 ? (
        <p className="hint">
          No catalog filament matches.{" "}
          <button type="button" className="text-link" onClick={() => onStart({ kind: "blank" })}>
            Start blank
          </button>
        </p>
      ) : null}
    </div>
  );
}

/** Your spools to start from, by number. */
function SpoolChoice({ chosen, onStart }: { chosen: number; onStart: (start: Start) => void }) {
  const { shelf } = useShelf();
  const spools = (shelf?.groups ?? []).flatMap((group) =>
    group.spools.map((spool) => ({
      number: spool.number,
      name: [`#${spool.number}`, spool.color?.name, group.filament && `${group.filament.brand} ${group.filament.name}`]
        .filter(Boolean)
        .join(" · "),
    })),
  );
  return (
    <label className="spool-field wide">
      <span>Your spool</span>
      <select value={chosen || ""} onChange={(event) => onStart({ kind: "spool", number: Number(event.target.value) })}>
        <option value="" disabled>
          Choose a spool
        </option>
        {spools.map((spool) => (
          <option key={spool.number} value={spool.number}>
            {spool.name}
          </option>
        ))}
      </select>
    </label>
  );
}
