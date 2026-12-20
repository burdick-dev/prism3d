import "./card.css";
import { type ReactNode, useId } from "react";
import { useAccess } from "../../access";
import { noDetails } from "../data/details";
import { doorRaised, printerMessages, ranOutSlot } from "../data/errors";
import { availableControls, idle, type Printer, type Reach, reach } from "../data/printers";
import type { Outcome } from "../data/requests";
import type { PrinterPowerReading } from "../data/use-power-readings";
import { CameraButton } from "./camera";
import { CardCameraButton, CardCameraFeed } from "./card-camera";
import { ControlAccess } from "./control-access";
import { type CardControlActions, CardControls } from "./controls";
import { DetailsDisclosure, type PrinterDisclosure } from "./details-disclosure";
import { CardFacts } from "./facts";
import { CardFans } from "./fans";
import { CardFilament } from "./filament";
import { FilamentMonitoring } from "./filament-details";
import { CardJob } from "./job";
import { Machine } from "./machine";
import { CardMenu } from "./menu";
import { CardNozzles } from "./readings";
import { LastTemperatures, Temperatures } from "./temperatures";

export type CardActions = CardControlActions & {
  onEdit?: () => void;
  onRemove: () => void;
  /** Sets a heater's target; the setter shows a refusal. */
  onSetTemperature?: (heater: string, target: number) => Promise<Outcome>;
  /** Sets a fan's speed; the setter shows a refusal. */
  onSetFan?: (fan: string, percent: number) => Promise<Outcome>;
  /** Switches the air duct's mode; a refusal shows under it. */
  onSetAirDuct?: (mode: number) => Promise<Outcome>;
  /** Says the plate is clear after a job ended; a refusal shows under the prompt. */
  onPlateCleared?: () => Promise<Outcome>;
};

type CameraSlot = { feed: ReactNode; open: boolean; onToggle: () => void };

/** Without `actions` the card only shows the printer; with them it offers its menu and controls. */
export function PrinterCard({
  printer,
  printTotal,
  actions,
  disclosure,
  cameraSlot,
  headerAction,
  powerReading,
  refreshPower,
}: {
  printer: Printer;
  printTotal?: string;
  actions?: CardActions;
  disclosure?: PrinterDisclosure;
  /** Cameras view manages playback separately from the ordinary card's camera button. */
  cameraSlot?: CameraSlot;
  headerAction?: ReactNode;
  powerReading?: PrinterPowerReading;
  refreshPower?: () => void;
}) {
  const state = reach(printer);
  const access = useAccess();
  if (access.role !== "admin" && actions) actions = { ...actions, onEdit: undefined };
  const details = printer.details ?? noDetails;
  const online = state !== "offline";
  const readingsId = useId();
  const showDetails = disclosure?.expanded ?? true;
  return (
    <article className={`card ${state}`}>
      <CardHeader
        printer={printer}
        state={state}
        actions={actions}
        disclosure={disclosure}
        readingsId={readingsId}
        cameraSlot={cameraSlot}
        headerAction={headerAction}
      />
      {cameraSlot ? cameraSlot.feed : online && <CardCameraFeed printer={printer} onControl={actions?.onControl} />}
      {online ? (
        <CardFacts
          details={details}
          doorRaised={doorRaised(printer)}
          notices={printerMessages(printer, !showDetails)}
          warningsOnly={!showDetails}
        />
      ) : null}
      <ControlAccess printer={printer} onEdit={actions?.onEdit} />
      {!actions && access.role === "member" && (
        <p className="quiet">
          {access.printer_ids !== null && !access.printer_ids.includes(printer.id)
            ? "View only · Printer access restricted"
            : "View only · No verified print owner"}
        </p>
      )}
      <CardJob printer={printer} state={state} onPlateCleared={actions?.onPlateCleared} printTotal={printTotal} />
      <div id={readingsId} hidden={!showDetails}>
        {showDetails ? <CardReadings printer={printer} state={state} actions={actions} /> : null}
      </div>
      <CardControls printer={printer} actions={actions} powerReading={powerReading} refreshPower={refreshPower} />
    </article>
  );
}

type Part = { printer: Printer; state: Reach; actions?: CardActions };

/** The picture, name and model, with the camera button and the menu. Reach shows in the job's state. */
function CardHeader({
  printer,
  state,
  actions,
  disclosure,
  readingsId,
  cameraSlot,
  headerAction,
}: Part & { disclosure?: PrinterDisclosure; readingsId: string; cameraSlot?: CameraSlot; headerAction?: ReactNode }) {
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
        <CameraHeaderButton printer={printer} state={state} cameraSlot={cameraSlot} />
        {actions?.onEdit ? <CardMenu name={printer.name} onEdit={actions.onEdit} onRemove={actions.onRemove} /> : null}
        {disclosure ? <DetailsDisclosure name={printer.name} panel={readingsId} {...disclosure} /> : null}
        {headerAction}
      </div>
    </header>
  );
}

function CameraHeaderButton({ printer, state, cameraSlot }: Part & { cameraSlot?: CameraSlot }) {
  if (state === "offline" || !printer.camera) return null;
  if (!cameraSlot) return <CardCameraButton printer={printer} />;
  return <CameraButton name={printer.name} pressed={cameraSlot.open} onToggle={cameraSlot.onToggle} />;
}

/** The temperatures, toolheads, fans and filament, one under another. */
function CardReadings({ printer, state, actions }: Part) {
  if (state === "offline") return <LastTemperatures printer={printer} />;
  const details = printer.details ?? noDetails;
  const monitoring = availableControls(printer).monitoring;
  const onSetAirDuct = monitoring ? undefined : actions?.onSetAirDuct;
  return (
    <>
      <Temperatures
        printer={printer}
        actions={{
          onSetTemperature: monitoring ? undefined : actions?.onSetTemperature,
          onSetAirDuct,
          onEdit: actions?.onEdit,
        }}
      />
      <CardNozzles details={details} />
      <CardFans
        printerId={printer.id}
        details={details}
        idle={idle(printer)}
        onSetFan={monitoring ? undefined : actions?.onSetFan}
        onSetAirDuct={onSetAirDuct}
        monitoring={monitoring}
        onEdit={actions?.onEdit}
      />
      {printer.slots ? (
        <FilamentMonitoring.Provider value={monitoring ? { onEdit: actions?.onEdit } : null}>
          <CardFilament
            printerId={printer.id}
            slots={printer.slots}
            units={details.units}
            ranOut={ranOutSlot(printer)}
            messages={printer.errors}
          />
        </FilamentMonitoring.Provider>
      ) : null}
    </>
  );
}
