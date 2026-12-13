import { printGrams, printName, printSubtitle } from "../data/prints";
import type { Spool } from "../data/spools";
import "./recent-prints.css";

/** A phone lists the three latest; a laptop all the service sends. */
const PHONE = 3;

/**
 * The prints the spool fed, newest first, with the grams each took off it (Figma 261:2730). A
 * spool the AMS reports a percent for counts as it prints; any other counts only a finished print.
 * Nothing until it has fed one. The "All prints" link waits for an All prints page.
 */
export function RecentPrints({ spool, narrow }: { spool: Spool; narrow: boolean }) {
  if (!spool.prints.length) return null;
  return (
    <section className="spool-panel spool-list spool-prints" aria-labelledby="prints-title">
      <header>
        <h2 id="prints-title">Recent prints</h2>
      </header>
      <ul>
        {spool.prints.slice(0, narrow ? PHONE : undefined).map((print) => {
          const grams = printGrams(print, narrow);
          return (
            <li key={print.job_id}>
              <span>
                <strong>{printName(print)}</strong>
                <small>{printSubtitle(print, narrow)}</small>
              </span>
              <span className={grams.measured ? "print-grams" : "print-grams unmeasured"}>{grams.text}</span>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
