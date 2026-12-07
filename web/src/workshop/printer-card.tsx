import type { ReactNode } from "react";
import { CardControls } from "./card-controls";
import { CardMenu } from "./card-menu";
import { Machine } from "./machine";
import {
  type Control,
  enclosureReadings,
  formatLeft,
  jobTitle,
  type Printer,
  progressPercent,
  type Reach,
  type Reading,
  reach,
  type Slot,
  secondsLeft,
  slotLabel,
  toolheadReadings,
} from "./printers";

export type CardActions = {
  onEdit: () => void;
  onRemove: () => void;
  onControl: (control: Control) => void;
  onStop: () => void;
  busy: boolean;
};

/** Without `actions` the card only shows the printer; with them it offers its menu and controls. */
export function PrinterCard({ printer, actions }: { printer: Printer; actions?: CardActions }) {
  const state = reach(printer);
  return (
    <article className={`card ${state}`}>
      <header>
        <span className="well">
          <Machine drawing={printer.model.drawing} />
        </span>
        <div>
          <h2>{printer.name}</h2>
          <p>{printer.model.description}</p>
          <p className={state === "offline" ? "reachable lost" : "reachable"}>
            <i aria-hidden="true" />
            {state === "offline" ? "Not reachable" : "Reachable"}
          </p>
        </div>
        {actions ? <CardMenu name={printer.name} onEdit={actions.onEdit} onRemove={actions.onRemove} /> : null}
      </header>
      <CardSection title="Job">
        <p className={`state ${state}`}>{reachLabel(state)}</p>
        <p className="job">{jobTitle(printer)}</p>
        <Progress printer={printer} />
      </CardSection>
      {state === "offline" ? null : <Temperatures printer={printer} />}
      {state === "offline" || !printer.slots ? null : <Loaded slots={printer.slots} />}
      {actions ? (
        <CardControls printer={printer} busy={actions.busy} onControl={actions.onControl} onStop={actions.onStop} />
      ) : null}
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
  const left = secondsLeft(printer);
  return (
    <>
      <div
        className="bar"
        role="progressbar"
        aria-label="Job progress"
        aria-valuenow={progress}
        aria-valuemin={0}
        aria-valuemax={100}
      >
        <span style={{ width: `${progress}%` }} />
      </div>
      <p className="meta">
        <strong>{progress}%</strong>
        {left == null ? null : <span>{formatLeft(left)}</span>}
      </p>
    </>
  );
}

function Temperatures({ printer }: { printer: Printer }) {
  const toolheads = toolheadReadings(printer);
  const enclosure = enclosureReadings(printer);
  if (toolheads.length === 0 && enclosure.length === 0) return null;
  return (
    <CardSection title="Temperatures">
      {toolheads.length ? <Tiles readings={toolheads} className="toolheads" /> : null}
      {enclosure.length ? <Tiles readings={enclosure} className="enclosure" /> : null}
    </CardSection>
  );
}

function Tiles({ readings, className }: { readings: Reading[]; className: string }) {
  return (
    <div className={`temps ${className}`}>
      {readings.map((reading) => (
        <p key={reading.label} className={reading.active ? "active" : undefined}>
          <span>{reading.label}</span>
          {reading.active ? <em>Active</em> : null}
          <strong>{Math.round(reading.value)}°</strong>
        </p>
      ))}
    </div>
  );
}

function Loaded({ slots }: { slots: Slot[] }) {
  if (slots.length === 0) return null;
  return (
    <CardSection title="Loaded">
      <div className="slots">
        {slots.map((slot) => (
          <p key={slot.index} className={slot.loaded ? "loaded" : "empty-slot"}>
            <span>
              {slot.color ? <i style={{ background: slot.color }} aria-hidden="true" /> : null}
              {slot.index}
            </span>
            <strong>{slotLabel(slot)}</strong>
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
