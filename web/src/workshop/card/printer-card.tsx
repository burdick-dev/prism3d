import "./card.css";
import { type ReactNode, useId } from "react";
import { useAccess } from "../../access";
import { noDetails } from "../data/details";
import { doorRaised, printerMessages, ranOutSlot } from "../data/errors";
import type { FleetPrinter } from "../data/fleet-printer";
import { availableControls, idle, type Printer, type Reach, reach } from "../data/printers";
import type { PrusaLink } from "../data/prusa-links";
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
import { PreparationCheck } from "./preparation-check";
import { useConnectionMenu, useLocalMatch } from "./prusa-connections";
import { useSnapshotControl } from "./prusa-snapshot";
import { PrusaSources } from "./prusa-sources";
import { CardNozzles } from "./readings";
import { U1Connection, U1Nozzles } from "./snapmaker-u1";
import { LastTemperatures, Temperatures } from "./temperatures";

export type CardActions = CardControlActions & {
  onEdit?: (() => void) | undefined;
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

export type CameraSlot = { feed: ReactNode; open: boolean; onToggle: () => void };

function ViewOnly({ printer }: { printer: Printer }) {
  const access = useAccess();
  if (access.role !== "member") return null;
  const restricted = access.printer_ids !== null && !access.printer_ids.includes(printer.id);
  return (
    <p className="quiet">
      {restricted ? "View only · Printer access restricted" : "View only · No verified print owner"}
    </p>
  );
}

/** Without `actions` the card only shows the printer; with them it offers its menu and controls. */
export function PrinterCard({
  printer: source,
  printTotal,
  actions,
  disclosure,
  cameraSlot,
  headerAction,
  powerReading,
  refreshPower,
}: {
  printer: Printer;
  printTotal?: string | undefined;
  actions?: CardActions | undefined;
  disclosure?: PrinterDisclosure | undefined;
  /** Cameras view manages playback separately from the ordinary card's camera button. */
  cameraSlot?: CameraSlot;
  headerAction?: ReactNode;
  powerReading?: PrinterPowerReading | undefined;
  refreshPower?: () => void;
}) {
  const link = useLocalMatch(source.id);
  const snapshot = useSnapshotControl(source);
  // Heater graphs, history and controls always use the real workshop ID,
  // even when the signed-in viewer has a separate Buddy3D camera.
  const printer = link?.local ?? source;
  const state = reach(printer);
  const details = printer.details ?? noDetails;
  const online = state !== "offline";
  const showDetails = disclosure?.expanded ?? true;
  return (
    <PrinterCardFrame
      printer={source}
      state={state}
      actions={actions}
      disclosure={disclosure}
      cameraButton={online && <CameraHeaderButton printer={source} cameraSlot={cameraSlot} />}
      headerAction={headerAction}
      details={<CardReadings printer={printer} state={state} actions={actions} link={link} />}
      footer={
        <CardControls printer={printer} actions={actions} powerReading={powerReading} refreshPower={refreshPower} />
      }
    >
      {link && <PrusaSources link={link} />}
      <U1Connection printer={printer} expanded={showDetails} />
      {cameraSlot ? cameraSlot.feed : online && <CardCameraFeed printer={source} onControl={actions?.onControl} />}
      {snapshot}
      {online ? (
        <CardFacts
          details={details}
          doorRaised={doorRaised(printer)}
          notices={printerMessages(printer, !showDetails)}
          warningsOnly={!showDetails}
        />
      ) : null}
      <ControlAccess printer={printer} onEdit={actions?.onEdit} />
      {!actions && <ViewOnly printer={printer} />}
      <PreparationCheck printer={printer} state={state} />
      <CardJob
        printer={printer}
        link={link}
        state={state}
        onPlateCleared={actions?.onPlateCleared}
        offerRecovery={!!actions}
        printTotal={printTotal}
      />
    </PrinterCardFrame>
  );
}

type Part = { printer: Printer; state: Reach; actions?: CardActions | undefined };

/** All fleet entries use the same layout and disclosure, without sharing command handlers. */
export function PrinterCardFrame({
  printer,
  state,
  actions,
  disclosure,
  cameraButton,
  headerAction,
  children,
  details,
  footer,
}: {
  printer: FleetPrinter;
  state: Reach | "unknown";
  actions?: Pick<CardActions, "onEdit" | "onRemove"> | undefined;
  disclosure?: PrinterDisclosure | undefined;
  cameraButton?: ReactNode;
  headerAction?: ReactNode;
  children: ReactNode;
  details: ReactNode;
  footer: ReactNode;
}) {
  const readingsId = useId();
  const showDetails = disclosure?.expanded ?? true;
  const { shared, connection } = useConnectionMenu(printer);
  const local = useLocalMatch(printer.id)?.local ?? ("snapshot" in printer ? undefined : printer);
  const menu = shared ?? actions;
  return (
    <article className={`card ${state}`} aria-label={printer.name}>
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
          {cameraButton}
          {menu?.onEdit || connection ? (
            <CardMenu
              name={printer.name}
              platePrinter={menu?.onEdit && local?.id}
              onEdit={menu?.onEdit}
              onRemove={menu?.onEdit && menu.onRemove}
              shared={!!shared}
              connection={connection}
            />
          ) : null}
          {disclosure ? <DetailsDisclosure name={printer.name} panel={readingsId} {...disclosure} /> : null}
          {headerAction}
        </div>
      </header>
      {children}
      <div id={readingsId} hidden={!showDetails}>
        {showDetails ? details : null}
      </div>
      {footer}
    </article>
  );
}

export function CameraHeaderButton({
  printer,
  cameraSlot,
}: {
  printer: FleetPrinter;
  cameraSlot?: CameraSlot | undefined;
}) {
  if (!printer.camera) return null;
  if (!cameraSlot) return <CardCameraButton printer={printer} />;
  return <CameraButton name={printer.name} pressed={cameraSlot.open} onToggle={cameraSlot.onToggle} />;
}

/** The temperatures, toolheads, fans and filament, one under another. */
function CardReadings({ printer, state, actions, link }: Part & { link?: PrusaLink | undefined }) {
  if (state === "offline") return <LastTemperatures printer={printer} />;
  const details = printer.details ?? noDetails;
  const monitoring = availableControls(printer).monitoring;
  const onSetAirDuct = monitoring ? undefined : actions?.onSetAirDuct;
  return (
    <>
      <Temperatures
        printer={printer}
        link={link}
        actions={{
          onSetTemperature: monitoring ? undefined : actions?.onSetTemperature,
          onSetAirDuct,
          onEdit: actions?.onEdit,
        }}
      />
      <CardNozzles details={details} />
      <U1Nozzles printer={printer} />
      <CardFans
        printerId={printer.id}
        details={details}
        idle={idle(printer)}
        onSetFan={monitoring ? undefined : actions?.onSetFan}
        onSetAirDuct={onSetAirDuct}
        monitoring={monitoring}
        onEdit={actions?.onEdit}
      />
      <FilamentMonitoring.Provider value={monitoring ? { onEdit: actions?.onEdit } : null}>
        <CardFilament
          printerId={printer.id}
          slots={printer.slots ?? []}
          units={details.units}
          ranOut={ranOutSlot(printer)}
          messages={printer.errors}
        />
      </FilamentMonitoring.Provider>
    </>
  );
}
