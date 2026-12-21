import type { ReactNode } from "react";
import { Banner, Button } from "../../ui";
import type { PersonalPrinter } from "../data/fleet-printer";
import { type PrusaFleet, usePrusaAction } from "../data/use-prusa-fleet";
import { CardCameraFeed } from "./card-camera";
import type { PrinterDisclosure } from "./details-disclosure";
import { CardFilament } from "./filament";
import { FilamentMonitoring } from "./filament-details";
import { CameraHeaderButton, type CameraSlot, PrinterCardFrame } from "./printer-card";
import { useCloudActions, useLocalMatch } from "./prusa-connections";
import { PrusaJob, PrusaTemperatures } from "./prusa-readings";
import "./prusa-card.css";

type Props = {
  printer: PersonalPrinter;
  fleet: PrusaFleet;
  disclosure?: PrinterDisclosure;
  headerAction?: ReactNode;
  cameraSlot?: CameraSlot;
};

export function PrusaCard({ printer, fleet, disclosure, headerAction, cameraSlot }: Props) {
  const { snapshot, reading } = printer;
  const { busy, run, notice } = usePrusaAction(snapshot, fleet);
  const actions = useCloudActions(snapshot);
  const linked = useLocalMatch(printer.id);
  return (
    <PrinterCardFrame
      printer={printer}
      state={reading.tone}
      disclosure={disclosure}
      headerAction={headerAction}
      cameraButton={<CameraHeaderButton printer={printer} cameraSlot={cameraSlot} />}
      actions={actions}
      details={
        <>
          <ConnectionDetails printer={printer} />
          {linked && (
            <FilamentMonitoring.Provider value={{}}>
              <CardFilament
                printerId={linked.local.id}
                slots={linked.local.slots ?? []}
                units={linked.local.details?.units ?? []}
                manualOnly
              />
            </FilamentMonitoring.Provider>
          )}
        </>
      }
      footer={
        <div className="prusa-check">
          <p className="job-detail">
            {snapshot.stale && <strong>Saved readings · </strong>}
            Last checked <time dateTime={snapshot.checked_at}>{new Date(snapshot.checked_at).toLocaleString()}</time>
          </p>
          <Button type="button" variant="secondary" disabled={busy} onClick={() => run("refresh")}>
            {busy ? "Refreshing…" : "Refresh"}
          </Button>
          {notice && <Banner>{notice}</Banner>}
        </div>
      }
    >
      {cameraSlot ? cameraSlot.feed : <CardCameraFeed printer={printer} />}
      {linked && <p className="job-detail prusa-route">PrusaLink unavailable · Cloud monitoring only</p>}
      <PrusaJob printer={printer} />
    </PrinterCardFrame>
  );
}

function ConnectionDetails({ printer }: { printer: PersonalPrinter }) {
  const { snapshot, temperatures, diameter, firmware } = printer;
  return (
    <>
      <PrusaTemperatures readings={temperatures} />
      <section className="prusa-details">
        <dl>
          {diameter !== null && (
            <>
              <dt>Nozzle diameter</dt>
              <dd>{diameter} mm</dd>
            </>
          )}
          {firmware && (
            <>
              <dt>Firmware</dt>
              <dd>{firmware}</dd>
            </>
          )}
          <dt>Connection</dt>
          <dd>{snapshot.connection}</dd>
          {snapshot.location && (
            <>
              <dt>Location</dt>
              <dd>{snapshot.location}</dd>
            </>
          )}
          {snapshot.online && (
            <>
              <dt>At last check</dt>
              <dd>Online</dd>
            </>
          )}
        </dl>
        <p className="job-detail">Private to your profile · Updates while viewing</p>
      </section>
    </>
  );
}
