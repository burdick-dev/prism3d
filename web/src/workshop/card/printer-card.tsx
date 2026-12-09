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
  return (
    <article className={`card ${state}`}>
      <CardHeader printer={printer} state={state} actions={actions} />
      {online ? <CardCameraFeed printer={printer} onControl={actions?.onControl} /> : null}
      {online ? <CardFacts details={details} /> : null}
      <CardBody printer={printer} state={state} actions={actions} />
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

type Part = { printer: Printer; state: Reach; actions?: CardActions };

/** The picture, name, model and reach, with the camera button and the menu. */
function CardHeader({ printer, state, actions }: Part) {
  const online = state !== "offline";
  return (
    <header>
      <span className="well">
        <Machine drawing={printer.model.drawing} />
      </span>
      <div>
        <h2 title={printer.name}>{printer.name}</h2>
        <p className="model" title={printer.model.description}>
          {printer.model.description}
        </p>
        <p className={online ? "reachable" : "reachable lost"}>
          <i aria-hidden="true" />
          {online ? "Reachable" : "Not reachable"}
        </p>
      </div>
      <div className="card-tools">
        {online ? <CardCameraButton printer={printer} /> : null}
        {actions ? <CardMenu name={printer.name} onEdit={actions.onEdit} onRemove={actions.onRemove} /> : null}
      </div>
    </header>
  );
}

/**
 * The job, temperatures, toolheads and fans, with the filament beside them on a wide card (600px
 * and over) and under them otherwise.
 */
function CardBody({ printer, state, actions }: Part) {
  const details = printer.details ?? noDetails;
  const online = state !== "offline";
  const side = online && printer.slots?.length ? printer.slots : null;
  return (
    <div className={side ? "card-body with-side" : "card-body"}>
      <div className="card-main">
        <CardJob printer={printer} state={state} />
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
      </div>
      {side ? (
        <div className="card-side">
          <CardFilament slots={side} units={details.units} />
        </div>
      ) : null}
    </div>
  );
}

/** The state, the job's name on one line (the full name is its title), plate and layer, and progress. */
function CardJob({ printer, state }: Part) {
  const detail = state === "offline" ? null : plateAndLayer(printer.details ?? noDetails);
  const title = jobTitle(printer);
  return (
    <CardSection title="Job">
      <p className={`state ${state}`}>{reachLabel(state)}</p>
      <p className="job" title={title}>
        {title}
      </p>
      {detail ? <p className="job-detail">{detail}</p> : null}
      <Progress printer={printer} />
    </CardSection>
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
