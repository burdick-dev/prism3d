import "./error-panel.css";
import { Button } from "../../ui";
import { levelLabel, type PrinterError } from "../data/errors";

/**
 * A Stop or Act error (Figma, Event workflows: Failed, Needs a person, Filament runs out): the
 * title with its level, what to do, and the printer's code, linked to the maker's page for it, or
 * the printer's own words. A paused job's Act error offers Resume; the panel offers nothing else.
 */
export function ErrorPanel({
  error,
  onResume,
  busy,
}: {
  error: PrinterError;
  /** Resumes the paused job; without it the panel offers no action. */
  onResume?: () => void;
  busy?: boolean;
}) {
  return (
    <section className={`error-panel ${error.level}`} aria-label={error.title}>
      <p className="error-title">
        <i aria-hidden="true" />
        <strong>{error.title}</strong>
        <span className="error-level">{levelLabel[error.level]}</span>
      </p>
      <p className="error-detail">{error.detail}</p>
      {error.said ? <p className="error-code">{error.said}</p> : null}
      {error.code ? <ErrorCode code={error.code} link={error.link} /> : null}
      {onResume ? (
        <Button type="button" disabled={busy} onClick={onResume}>
          Resume
        </Button>
      ) : null}
    </section>
  );
}

function ErrorCode({ code, link }: { code: string; link?: string }) {
  if (!link) return <p className="error-code">{code}</p>;
  return (
    <p className="error-code">
      <a href={link} target="_blank" rel="noreferrer">
        {code}
        <span aria-hidden="true"> ↗</span>
        <span className="visually-hidden"> (opens the maker's page)</span>
      </a>
    </p>
  );
}
