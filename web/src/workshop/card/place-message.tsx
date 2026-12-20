import "./place-message.css";
import { levelLabel, type PrinterError } from "../data/errors";
import { ErrorCode } from "./error-panel";

/**
 * The caution mark on the part of the card a message is about (Figma, Printer messages): "!" in
 * the level's color, muted for Info, amber for Check and Act, red for Stop. Its words are the
 * message's title, for a screen reader, unless the title is written beside it.
 */
export function CautionMark({ error, silent = false }: { error: PrinterError; silent?: boolean }) {
  if (silent) {
    return (
      <span className={`caution ${error.level}`} aria-hidden="true">
        !
      </span>
    );
  }
  return (
    <span className={`caution ${error.level}`}>
      <span aria-hidden="true">!</span>
      <span className="visually-hidden">
        {levelLabel[error.level]}: {error.title}
      </span>
    </span>
  );
}

/** A message where its part shows it: the title with its level, what to do, and the printer's code. */
export function PlaceMessage({ error }: { error: PrinterError }) {
  return (
    <section className={`place-message ${error.level}`} aria-label={error.title}>
      <p className="place-title">
        <i aria-hidden="true" />
        <strong>{error.title}</strong>
        <span className="place-level">{levelLabel[error.level]}</span>
      </p>
      <p>{error.detail}</p>
      {error.said ? <p>{error.said}</p> : null}
      {error.code ? <ErrorCode code={error.code} link={error.link} link_label={error.link_label} /> : null}
    </section>
  );
}
