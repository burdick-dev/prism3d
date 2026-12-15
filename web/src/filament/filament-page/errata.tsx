import type { Erratum } from "../data/catalog";
import { type HeldBack, type Note, ofSheet, stated, why } from "../data/errata";
import "./errata.css";

type Name = (property: string) => string;

/** "The sheet says “…”." when the catalog kept its words. */
const says = (erratum: Erratum) => (erratum.quote ? `The sheet says “${erratum.quote}”. ` : "");

/**
 * The footnote marks on a value the catalog held a sheet's value back from (Figma 337:3078). Each
 * links to its note under the data sheet; hovering or focusing it shows the note.
 */
export function Marks({ notes, name }: { notes: Note[] | undefined; name: Name }) {
  if (!notes?.length) return null;
  return (
    <sup className="erratum-marks">
      {notes.map(({ number, erratum }) => (
        <span key={number} className="erratum">
          <a href={`#erratum-${number}`} aria-describedby={`erratum-tip-${number}`}>
            {number}
          </a>
          <span role="tooltip" id={`erratum-tip-${number}`} className="erratum-tip">
            <strong>Held back: {stated(erratum, name)}</strong>
            <span>
              {says(erratum)}
              {why(erratum)}
            </span>
          </span>
        </span>
      ))}
    </sup>
  );
}

function OpenSheet({ url }: { url: string }) {
  return (
    <a href={url} rel="noreferrer" target="_blank">
      Open the sheet ↗
    </a>
  );
}

/** The held-back values' notes, numbered as their marks are, and the statements the catalog could
 * not place, under the data sheet. */
export function HeldBackList({ held, name }: { held: HeldBack; name: Name }) {
  if (held.notes.length === 0 && held.unplaced.length === 0) return null;
  return (
    <div className="held-back">
      <h3>Held back from the sheet</h3>
      {held.notes.length ? (
        <ol>
          {held.notes.map(({ number, erratum }) => (
            <li key={number} id={`erratum-${number}`} value={number}>
              {stated(erratum, name)}: {says(erratum)}
              {why(erratum)} <OpenSheet url={erratum.url} />
            </li>
          ))}
        </ol>
      ) : null}
      {held.unplaced.length ? (
        <ul>
          {held.unplaced.map((erratum, index) => (
            <li key={index}>
              {ofSheet(erratum) ? null : "Not placed: "}
              {says(erratum)}
              {why(erratum)} <OpenSheet url={erratum.url} />
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}
