import type { CSSProperties } from "react";
import { readingCaption } from "../data/card-text";
import { type PersonalPrinter, snapshotTimeLeft } from "../data/fleet-printer";
import type { Reading } from "../data/readings";
import { JobBar } from "./job-state";
import { PrinterGlyph } from "./printer-glyph";
import { CardSection } from "./section";

/** The estimate belongs to the saved check, not to the time this card was opened. */
export function PrusaJob({ printer, linked }: { printer: PersonalPrinter; linked: boolean }) {
  const { reading, progress, remaining, estimatedEnd } = printer;
  return (
    <section className="job-block" aria-label="Job">
      <p className="job-state" aria-live="polite">
        <span className={`state ${reading.tone}`}>
          <i aria-hidden="true" />
          {reading.label}
        </span>
        {!linked && (
          <span className="prusa-source">
            <PrinterGlyph name="cloud" />
            Prusa Connect
          </span>
        )}
        {progress !== null && <strong>{progress}%</strong>}
      </p>
      <PrusaEstimate remaining={remaining} estimatedEnd={estimatedEnd} />
      <JobBar progress={progress} preparing={false} />
    </section>
  );
}

export function PrusaEstimate({
  remaining,
  estimatedEnd,
}: {
  remaining?: number | null | undefined;
  estimatedEnd?: string | null | undefined;
}) {
  if (remaining == null && !estimatedEnd) return null;
  return (
    <p className="job-left prusa-estimate">
      {remaining != null && <strong>{snapshotTimeLeft(remaining)}</strong>}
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
  );
}

export function SnapshotTile({ reading }: { reading: Reading }) {
  const caption = readingCaption(reading, true);
  return (
    <div className="tile-anchor">
      <p>
        <span>{reading.label}</span>
        <strong>{Math.round(reading.value)}°</strong>
        {caption && <small className={caption.tone}>{caption.text}</small>}
      </p>
    </div>
  );
}

/** No heater panel or history: these tiles are a single read, not a local sensor. */
export function PrusaTemperatures({ readings }: { readings: Reading[] }) {
  if (!readings.length) return null;
  return (
    <CardSection title="Temperatures">
      <div className="temps" style={{ "--tiles": readings.length } as CSSProperties}>
        {readings.map((reading) => (
          <SnapshotTile key={reading.label} reading={reading} />
        ))}
      </div>
    </CardSection>
  );
}
