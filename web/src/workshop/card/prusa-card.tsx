import type { ReactNode } from "react";
import { useAccess } from "../../access";
import { Banner, Button } from "../../ui";
import { clockAt } from "../data/card-text";
import type { PersonalPrinter } from "../data/fleet-printer";
import type { PrusaLink } from "../data/prusa-links";
import { type PrusaFleet, usePrusaAction } from "../data/use-prusa-fleet";
import { CardCameraFeed } from "./card-camera";
import { TransportControls } from "./controls";
import type { PrinterDisclosure } from "./details-disclosure";
import { CardFilament } from "./filament";
import { FilamentMonitoring } from "./filament-details";
import { CardJob } from "./job";
import { CameraHeaderButton, type CameraSlot, PrinterCardFrame } from "./printer-card";
import { useCloudActions, useLocalMatch } from "./prusa-connections";
import { PrusaJob, PrusaTemperatures } from "./prusa-readings";
import { useSnapshotControl } from "./prusa-snapshot";
import { PrusaSources } from "./prusa-sources";
import { LastReadings, LastTemperatures } from "./temperatures";
import "./prusa-card.css";

type Props = {
  printer: PersonalPrinter;
  fleet: PrusaFleet;
  disclosure?: PrinterDisclosure | undefined;
  headerAction?: ReactNode;
  cameraSlot?: CameraSlot;
};

export function PrusaCard({ printer, fleet, disclosure, headerAction, cameraSlot }: Props) {
  const { snapshot, reading } = printer;
  const actions = useCloudActions(snapshot);
  const photo = useSnapshotControl(printer);
  const linked = useLocalMatch(printer.id);
  const offline = linked?.fresh ? undefined : linked;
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
          <ConnectionDetails printer={printer} offline={offline} />
          {linked && <SharedFilament local={linked.local} />}
        </>
      }
      footer={<PrusaCheck printer={printer} fleet={fleet} linked={!!linked} />}
    >
      {linked && <PrusaSources link={linked} />}
      {cameraSlot ? cameraSlot.feed : <CardCameraFeed printer={printer} />}
      {photo}
      {offline ? <OfflineJob link={offline} printer={printer} /> : <PrusaJob printer={printer} linked={!!linked} />}
    </PrinterCardFrame>
  );
}

function SharedFilament({ local }: Pick<PrusaLink, "local">) {
  return (
    <FilamentMonitoring.Provider value={{}}>
      <CardFilament printerId={local.id} slots={local.slots ?? []} units={local.details?.units ?? []} manualOnly />
    </FilamentMonitoring.Provider>
  );
}

function PrusaCheck({ printer, fleet, linked }: Props & { linked: boolean }) {
  const { snapshot, reading } = printer;
  const { busy, run, notice, code } = usePrusaAction(snapshot, fleet);
  return (
    <div className="prusa-check card-controls">
      {linked && <FallbackControls tone={reading.tone} />}
      {!linked && snapshot.checked_at && (
        <p className="job-detail">
          {snapshot.stale && <strong>Saved readings · </strong>}
          Last checked <time dateTime={snapshot.checked_at}>{new Date(snapshot.checked_at).toLocaleString()}</time>
        </p>
      )}
      <Button type="button" variant="secondary" disabled={busy} onClick={() => run("refresh")}>
        {busy ? "Refreshing…" : "Refresh"}
      </Button>
      {notice && <Banner code={code}>{notice}</Banner>}
    </div>
  );
}

function FallbackControls({ tone }: { tone: PersonalPrinter["reading"]["tone"] }) {
  if (useAccess().role !== "admin") return null;
  if (tone === "printing") return <TransportControls control="pause" />;
  return tone === "paused" ? <TransportControls control="resume" /> : null;
}

function OfflineJob({ link, printer }: { link: PrusaLink; printer: PersonalPrinter }) {
  if (link.lastCloud == null) return <CardJob printer={link.local} state="offline" />;
  return (
    <>
      <PrusaJob printer={printer} linked />
      <p className="job-detail">Trying to reconnect · last seen {clockAt(link.lastCloud)}</p>
    </>
  );
}

function ConnectionDetails({ printer, offline }: { printer: PersonalPrinter; offline?: PrusaLink | undefined }) {
  if (offline) {
    return offline.lastCloud != null ? (
      <LastReadings readings={offline.cloud.temperatures} at={offline.lastCloud} />
    ) : (
      <LastTemperatures printer={offline.local} />
    );
  }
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
