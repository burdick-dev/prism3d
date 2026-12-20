import type { CSSProperties } from "react";
import { readingCaption } from "../data/card-text";
import { type PersonalPrinter, snapshotTimeLeft } from "../data/fleet-printer";
import type { Reading } from "../data/readings";
import { JobBar } from "./job-state";
import { CardSection } from "./section";

/** The estimate belongs to the saved check, not to the time this card was opened. */
export function PrusaJob({ printer }: { printer: PersonalPrinter }) {
  const { reading, progress, remaining, estimatedEnd } = printer;
  return (
    <section className="job-block" aria-label="Job">
      <p className="job-state" aria-live="polite">
        <span className={`state ${reading.tone}`}>
          <i aria-hidden="true" />
          {reading.label}
        </span>
        <span className="prusa-source">
          <svg width="16" height="16" viewBox="0 0 20 20" fill="none" aria-hidden="true">
            <path
              d="M5 16a4 4 0 0 1-.7-7.94A5.8 5.8 0 0 1 15.55 7 4.55 4.55 0 0 1 15 16Z"
              stroke="currentColor"
              strokeWidth="1.5"
            />
          </svg>
          Prusa Connect
        </span>
        {progress !== null && <strong>{progress}%</strong>}
      </p>
      {(remaining !== null || estimatedEnd) && (
        <p className="job-left prusa-estimate">
          {remaining !== null && <strong>{snapshotTimeLeft(remaining)}</strong>}
          {estimatedEnd && (
            <span>
              Est. finish{" "}
              <time dateTime={estimatedEnd}>
                {new Date(estimatedEnd).toLocaleString(undefined, {
                  month: "short",
                  day: "numeric",
                  hour: "numeric",
                  minute: "2-digit",
                })}
              </time>
            </span>
          )}
        </p>
      )}
      <JobBar progress={progress} preparing={false} />
    </section>
  );
}

/** No heater panel or history: these tiles are a single read, not a local sensor. */
export function PrusaTemperatures({ readings }: { readings: Reading[] }) {
  if (!readings.length) return null;
  return (
    <CardSection title="Temperatures">
      <div className="temps" style={{ "--tiles": readings.length } as CSSProperties}>
        {readings.map((reading) => {
          const caption = readingCaption(reading, true);
          return (
            <div className="tile-anchor" key={reading.label}>
              <p>
                <span>{reading.label}</span>
                <strong>{Math.round(reading.value)}°</strong>
                {caption && <small className={caption.tone}>{caption.text}</small>}
              </p>
            </div>
          );
        })}
      </div>
    </CardSection>
  );
}
