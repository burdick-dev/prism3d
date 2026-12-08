import "./card.css";
import { noDetails, plateAndLayer } from "../data/details";
import {
  type Control,
  formatLeft,
  idle,
  jobTitle,
  type Printer,
  progressPercent,
  type Reach,
  reach,
  secondsLeft,
} from "../data/printers";
import type { Outcome } from "../data/requests";
import { CardCameraButton, CardCameraFeed } from "./card-camera";
import { CardControls } from "./controls";
import { CardFacts } from "./facts";
import { CardFans } from "./fans";
import { CardFilament } from "./filament";
import type { Home, Jog } from "./jog";
import { Machine } from "./machine";
import { CardMenu } from "./menu";
import { CardNozzles } from "./readings";
import { CardSection } from "./section";
import { Temperatures } from "./temperatures";

export type CardActions = {
  onEdit: () => void;
  onRemove: () => void;
  onControl: (control: Control) => void;
  onStop: () => void;
  /** Sets a heater's target; the setter shows a refusal. */
  onSetTemperature?: (heater: string, target: number) => Promise<Outcome>;
  /** Sets a fan's speed; the setter shows a refusal. */
  onSetFan?: (fan: string, percent: number) => Promise<Outcome>;
  /** Switches the air duct's mode; a refusal shows under it. */
  onSetAirDuct?: (mode: number) => Promise<Outcome>;
  /** Moves one axis, or homes; the jog panel shows a refusal. */
  onJog?: Jog;
  onHome?: Home;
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
        <div className="card-tools">
          {online ? <CardCameraButton printer={printer} /> : null}
          {actions ? <CardMenu name={printer.name} onEdit={actions.onEdit} onRemove={actions.onRemove} /> : null}
        </div>
      </header>
      {online ? <CardCameraFeed printer={printer} onControl={actions?.onControl} /> : null}
      {online ? <CardFacts details={details} /> : null}
      <CardSection title="Job">
        <p className={`state ${state}`}>{reachLabel(state)}</p>
        <p className="job">{jobTitle(printer)}</p>
        {online && detail ? <p className="job-detail">{detail}</p> : null}
        <Progress printer={printer} />
      </CardSection>
      {online ? <Temperatures printer={printer} onSetTemperature={actions?.onSetTemperature} /> : null}
      {online ? <CardNozzles details={details} /> : null}
      {online ? (
        <CardFans
          details={details}
          idle={idle(printer)}
          onSetFan={actions?.onSetFan}
          onSetAirDuct={actions?.onSetAirDuct}
        />
      ) : null}
      {online && printer.slots ? <CardFilament slots={printer.slots} units={details.units} /> : null}
      {actions ? (
        <CardControls
          printer={printer}
          busy={actions.busy}
          onControl={actions.onControl}
          onStop={actions.onStop}
          onJog={actions.onJog}
          onHome={actions.onHome}
        />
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
