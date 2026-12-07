import "./card.css";
import { noDetails, plateAndLayer } from "../data/details";
import { describes, tileStatus } from "../data/nozzle";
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
  secondsLeft,
  toolheadReadings,
} from "../data/printers";
import { CardControls } from "./controls";
import { CardFacts } from "./facts";
import { CardFilament } from "./filament";
import { Machine } from "./machine";
import { CardMenu } from "./menu";
import { NozzleWithDetails } from "./nozzle-details";
import { CardFans, CardNozzles } from "./readings";
import { CardSection } from "./section";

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
  const details = printer.details ?? noDetails;
  const online = state !== "offline";
  const detail = plateAndLayer(details);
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
      {online ? <CardFacts details={details} /> : null}
      <CardSection title="Job">
        <p className={`state ${state}`}>{reachLabel(state)}</p>
        <p className="job">{jobTitle(printer)}</p>
        {online && detail ? <p className="job-detail">{detail}</p> : null}
        <Progress printer={printer} />
      </CardSection>
      {online ? <Temperatures printer={printer} /> : null}
      {online ? <CardNozzles details={details} /> : null}
      {online ? <CardFans details={details} /> : null}
      {online && printer.slots ? <CardFilament slots={printer.slots} units={details.units} /> : null}
      {actions ? (
        <CardControls printer={printer} busy={actions.busy} onControl={actions.onControl} onStop={actions.onStop} />
      ) : null}
    </article>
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
      {readings.map((reading) => {
        const content = (
          <>
            <span>{reading.label}</span>
            {reading.active ? <em>Active</em> : null}
            <strong>{Math.round(reading.value)}°</strong>
          </>
        );
        if (!describes(reading.nozzle)) {
          return (
            <p key={reading.label} className={reading.active ? "active" : undefined}>
              {content}
            </p>
          );
        }
        return (
          <NozzleWithDetails
            key={reading.label}
            title={reading.label}
            status={tileStatus(reading.active, reading.several, reading.activeKnown)}
            nozzle={reading.nozzle}
            className={reading.active ? "tile active" : "tile"}
          >
            {content}
          </NozzleWithDetails>
        );
      })}
    </div>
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
