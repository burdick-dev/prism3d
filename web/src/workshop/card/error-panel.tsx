import "./error-panel.css";
import type { ReactNode } from "react";
import { levelLabel, type PrinterError } from "../data/errors";

/**
 * A Stop or Act error (Figma, Event workflows: Failed, Needs a person, Filament runs out): the
 * title with its level, what to do, and the printer's code, linked to the maker's page for it, or
 * the printer's own words. Pause, Resume, and Stop stay in the card's controls; only actions that
 * belong to this error go here.
 */
export function ErrorPanel({ error, children }: { error: PrinterError; children?: ReactNode }) {
  return (
    <section className={`error-panel ${error.level}`} aria-label={error.title}>
      <p className="error-title">
        <i aria-hidden="true" />
        <strong>{error.title}</strong>
        <span className="error-level">{levelLabel[error.level]}</span>
      </p>
      <p className="error-detail">{error.detail}</p>
      {error.said ? <p className="error-code">{error.said}</p> : null}
      {error.code ? <ErrorCode code={error.code} link={error.link} link_label={error.link_label} /> : null}
      {children}
    </section>
  );
}

export function ErrorCode({ code, link, link_label }: { code: string } & Pick<PrinterError, "link" | "link_label">) {
  if (!link) return <p className="error-code">{code}</p>;
  return (
    <p className="error-code">
      {link_label && (
        <>
          <span>{code}</span>
          {" · "}
        </>
      )}
      <a href={link} target="_blank" rel="noreferrer">
        {link_label ?? code}
        <span aria-hidden="true"> ↗</span>
        <span className="visually-hidden"> (opens the maker's page)</span>
      </a>
    </p>
  );
}
