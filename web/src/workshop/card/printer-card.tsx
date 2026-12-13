import "./card.css";
import { noDetails } from "../data/details";
import { doorRaised, printerMessages, ranOutSlot } from "../data/errors";
import { type Control, idle, type Printer, type Reach, reach } from "../data/printers";
import type { Outcome } from "../data/requests";
import type { PrinterPowerReading } from "../data/use-power-readings";
import { CardCameraButton, CardCameraFeed } from "./card-camera";
import { CardControls } from "./controls";
import { CardFacts } from "./facts";
import { CardFans } from "./fans";
import { CardFilament } from "./filament";
import { CardJob } from "./job";
import type { Home, Jog } from "./jog";
import { Machine } from "./machine";
import { CardMenu } from "./menu";
import { CardPowerReadings } from "./power-readings";
import { CardNozzles } from "./readings";
import { LastTemperatures, Temperatures } from "./temperatures";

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
  /** Says the plate is clear after a job ended; a refusal shows under the prompt. */
  onPlateCleared?: () => Promise<Outcome>;
  busy: boolean;
};

/** Without `actions` the card only shows the printer; with them it offers its menu and controls. */
export function PrinterCard({
  printer,
  actions,
  powerReading,
  refreshPower,
}: {
  printer: Printer;
  actions?: CardActions;
  powerReading?: PrinterPowerReading;
  refreshPower?: () => void;
}) {
  const state = reach(printer);
  const details = printer.details ?? noDetails;
  const online = state !== "offline";
  return (
    <article className={`card ${state}`}>
      <CardHeader printer={printer} state={state} actions={actions} />
      {online ? <CardCameraFeed printer={printer} onControl={actions?.onControl} /> : null}
      {online ? (
        <CardFacts details={details} doorRaised={doorRaised(printer)} notices={printerMessages(printer)} />
      ) : null}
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
      <CardPowerReadings printer={printer} reading={powerReading} refresh={actions ? refreshPower : undefined} />
    </article>
  );
}

type Part = { printer: Printer; state: Reach; actions?: CardActions };

/** The picture, name and model, with the camera button and the menu. Reach shows in the job's state. */
function CardHeader({ printer, state, actions }: Part) {
  const online = state !== "offline";
  return (
    <header>
      <span className="well">
        <Machine drawing={printer.model.drawing} />
      </span>
      <div>
        <h2 title={printer.name}>{printer.name}</h2>
        <p className="model" title={printer.model.name}>
          {printer.model.name}
        </p>
      </div>
      <div className="card-tools">
        {online ? <CardCameraButton printer={printer} /> : null}
        {actions ? <CardMenu name={printer.name} onEdit={actions.onEdit} onRemove={actions.onRemove} /> : null}
      </div>
    </header>
  );
}

/** The job, temperatures, toolheads, fans and filament, one under another. */
function CardBody({ printer, state, actions }: Part) {
  const details = printer.details ?? noDetails;
  const online = state !== "offline";
  return (
    <>
      <CardJob printer={printer} state={state} onPlateCleared={actions?.onPlateCleared} />
      {online ? (
        <Temperatures
          printer={printer}
          actions={{ onSetTemperature: actions?.onSetTemperature, onSetAirDuct: actions?.onSetAirDuct }}
        />
      ) : (
        <LastTemperatures printer={printer} />
      )}
      {online ? <CardNozzles details={details} /> : null}
      {online ? (
        <CardFans
          printerId={printer.id}
          details={details}
          idle={idle(printer)}
          onSetFan={actions?.onSetFan}
          onSetAirDuct={actions?.onSetAirDuct}
        />
      ) : null}
      {online && printer.slots ? (
        <CardFilament
          printerId={printer.id}
          slots={printer.slots}
          units={details.units}
          ranOut={ranOutSlot(printer)}
          messages={printer.errors}
        />
      ) : null}
    </>
  );
}
