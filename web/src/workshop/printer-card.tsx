import type { ReactNode } from "react";
import { jobTitle, progressPercent, reach, type Printer, type Reach } from "./printers";
import { Button } from "../ui";

export function PrinterCard({ printer }: { printer: Printer }) {
  const state = reach(printer);
  return (
    <article className="card">
      <header>
        <span className="machine" aria-hidden="true" />
        <div>
          <h2>{printer.name}</h2>
          <p>{printer.address}</p>
        </div>
        <em className={state}>{reachLabel(state)}</em>
      </header>
      <CardSection title="Job">
        <p className="job">{jobTitle(printer)}</p>
        <Progress printer={printer} />
      </CardSection>
      <Temperatures printer={printer} />
      <div className="actions">
        <Button type="button" variant="secondary" disabled>
          Pause
        </Button>
        <Button type="button" variant="secondary" disabled>
          Stop
        </Button>
      </div>
    </article>
  );
}

export function CardSection({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section>
      <h3>{title}</h3>
      {children}
    </section>
  );
}

function Progress({ printer }: { printer: Printer }) {
  const progress = progressPercent(printer);
  if (progress == null) return null;
  return (
    <div className="progress" aria-label={`${progress} percent`}>
      <span style={{ width: `${progress}%` }} />
      <strong>{progress}%</strong>
    </div>
  );
}

function Temperatures({ printer }: { printer: Printer }) {
  const readings = [
    printer.nozzle_temp != null ? { label: "Nozzle", value: printer.nozzle_temp } : null,
    printer.bed_temp != null ? { label: "Bed", value: printer.bed_temp } : null,
  ].filter((reading) => reading != null);
  if (readings.length === 0) return null;
  return (
    <CardSection title="Temperatures">
      <div className="temps">
        {readings.map((reading) => (
          <p key={reading.label}>
            <span>{reading.label}</span>
            <strong>{Math.round(reading.value)}°</strong>
          </p>
        ))}
      </div>
    </CardSection>
  );
}

function reachLabel(state: Reach) {
  switch (state) {
    case "printing":
      return "Printing";
    case "paused":
      return "Paused";
    case "finished":
      return "Finished";
    case "failed":
      return "Failed";
    case "offline":
      return "Offline";
    default:
      return "Idle";
  }
}
