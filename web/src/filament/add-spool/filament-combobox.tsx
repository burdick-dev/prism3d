import { type KeyboardEvent, useEffect, useId, useState } from "react";
import { type Card, filtersFrom, searchFilaments } from "../data/catalog";
import { materialName } from "../data/format";
import type { Start } from "./custom-form";
import "./add-spool.css";
import "./custom-spool.css";

/** How many catalog filaments a search offers. */
const OFFERED = 6;

/** The catalog's filaments matching `query`: none for a blank query, [] when the search fails. */
function useMatches(query: string | null): Card[] | null {
  const [found, setFound] = useState<{ query: string; cards: Card[] } | null>(null);
  useEffect(() => {
    if (!query?.trim()) return;
    let live = true;
    void searchFilaments(filtersFrom(`?${new URLSearchParams({ q: query })}`), 0).then(
      (page) => live && setFound({ query, cards: page.filaments.slice(0, OFFERED) }),
      () => live && setFound({ query, cards: [] }),
    );
    return () => {
      live = false;
    };
  }, [query]);
  return query?.trim() && found?.query === query ? found.cards : null;
}

/**
 * Catalog filament (Figma 298:2778): one field showing the chosen filament, ▾, that searches the
 * catalog as you type and lists the matches under it. When none match, the way to start blank.
 */
export function FilamentCombobox({
  chosen,
  name,
  onStart,
  offerBlank = true,
}: {
  chosen: string;
  /** The chosen filament's brand and name, once known. */
  name: string | null;
  onStart: (start: Start) => void;
  /** Whether a search that finds nothing offers Start blank, as Add a custom spool does. */
  offerBlank?: boolean;
}) {
  const id = useId();
  const [query, setQuery] = useState<string | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  const [active, setActive] = useState(0);
  const matches = useMatches(query);
  const open = Boolean(matches?.length);
  const pick = (card: Card) => {
    setPicked(`${card.brand} ${card.name}`);
    setQuery(null);
    onStart({ kind: "filament", id: card.id });
  };
  const keys = (event: KeyboardEvent<HTMLInputElement>) => {
    const count = matches?.length ?? 0;
    if (event.key === "Enter") {
      event.preventDefault();
      const card = matches?.[active];
      if (card) pick(card);
    } else if (event.key === "Escape") {
      setQuery(null);
    } else if (count && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
      event.preventDefault();
      setActive((at) => (at + (event.key === "ArrowDown" ? 1 : count - 1)) % count);
    }
  };
  return (
    <div className="start-search">
      <div className="spool-field wide combo">
        <label htmlFor={`${id}-input`}>
          <span>Catalog filament</span>
        </label>
        <input
          id={`${id}-input`}
          role="combobox"
          aria-expanded={open}
          aria-controls={`${id}-list`}
          aria-autocomplete="list"
          aria-activedescendant={open ? `${id}-${active}` : undefined}
          placeholder="Search brands and filaments"
          value={query ?? (chosen ? (name ?? picked ?? "") : "")}
          onChange={(event) => {
            setQuery(event.target.value);
            setActive(0);
          }}
          onKeyDown={keys}
        />
        <span className="combo-arrow" aria-hidden="true">
          ▾
        </span>
      </div>
      {open ? (
        <div className="start-results" id={`${id}-list`} role="listbox" aria-label="Catalog filaments">
          {matches?.map((card, at) => (
            <div
              key={card.id}
              id={`${id}-${at}`}
              role="option"
              tabIndex={-1}
              aria-selected={at === active}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => pick(card)}
              onKeyDown={() => undefined}
            >
              {card.brand} {card.name} <small>{materialName(card.material)}</small>
            </div>
          ))}
        </div>
      ) : null}
      {matches?.length === 0 ? (
        <p className="hint">
          No catalog filament matches.
          {offerBlank ? (
            <>
              {" "}
              <button type="button" className="text-link" onClick={() => onStart({ kind: "blank" })}>
                Start blank
              </button>
            </>
          ) : null}
        </p>
      ) : null}
    </div>
  );
}
