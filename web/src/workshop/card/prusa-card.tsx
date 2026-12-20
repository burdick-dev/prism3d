import { type ReactNode, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { SettingsDialog } from "../../settings/settings-dialog";
import { Banner, Button, Field } from "../../ui";
import type { PersonalPrinter } from "../data/fleet-printer";
import { locationMaxLength } from "../data/requests";
import { type PrusaEdit, type PrusaFleet, type PrusaPrinter, usePrusaAction } from "../data/use-prusa-fleet";
import { useBuddyCamera } from "../forms/buddy-camera";
import { CardCameraFeed } from "./card-camera";
import type { PrinterDisclosure } from "./details-disclosure";
import { CameraHeaderButton, type CameraSlot, PrinterCardFrame } from "./printer-card";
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
  const [dialog, setDialog] = useState<"remove" | "edit" | null>(null);
  const { busy, run, reset, notice } = usePrusaAction(snapshot, fleet);
  function show(next: typeof dialog) {
    if (busy) return;
    reset();
    setDialog(next);
  }
  return (
    <PrinterCardFrame
      printer={printer}
      state={reading.tone}
      disclosure={disclosure}
      headerAction={headerAction}
      cameraButton={<CameraHeaderButton printer={printer} cameraSlot={cameraSlot} />}
      actions={{ onEdit: () => show("edit"), onRemove: () => show("remove") }}
      details={<ConnectionDetails printer={printer} />}
      footer={
        <div className="prusa-check">
          <p className="job-detail">
            Last checked <time dateTime={snapshot.checked_at}>{new Date(snapshot.checked_at).toLocaleString()}</time>
          </p>
          <Button type="button" variant="secondary" disabled={busy} onClick={() => run("refresh")}>
            {busy && !dialog ? "Refreshing…" : "Refresh"}
          </Button>
          {!dialog && notice && <Banner>{notice}</Banner>}
        </div>
      }
    >
      {cameraSlot ? cameraSlot.feed : <CardCameraFeed printer={printer} />}
      <PrusaJob printer={printer} />
      {dialog === "edit" && (
        <Edit
          printer={snapshot}
          notice={notice}
          busy={busy}
          cancel={() => show(null)}
          save={(changes) =>
            run(changes, {
              onSuccess: (status) => {
                if (status === 204) setDialog(null);
              },
            })
          }
        />
      )}
      {dialog === "remove" && (
        <ConfirmDialog
          title={`Remove ${printer.name}?`}
          confirm="Remove printer"
          busyConfirm="Removing…"
          notice={notice}
          busy={busy}
          onCancel={() => show(null)}
          onConfirm={() => run("remove")}
        >
          Remove this printer only from your profile. Your Prusa connection ({snapshot.connection}), shared printers and
          other profiles stay unchanged.
        </ConfirmDialog>
      )}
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
        <p className="job-detail">Private to your profile · Refresh printer status manually</p>
      </section>
    </>
  );
}

function Edit({
  printer,
  notice,
  busy,
  cancel,
  save,
}: {
  printer: PrusaPrinter;
  notice: string | null;
  busy: boolean;
  cancel: () => void;
  save: (changes: PrusaEdit) => void;
}) {
  const [name, setName] = useState(printer.name);
  const [location, setLocation] = useState(printer.location ?? "");
  const camera = useBuddyCamera(printer);
  const disabled = busy || !name.trim() || camera.invalid;
  return (
    <SettingsDialog className="prusa-edit" heading="Edit printer" busy={busy} onCancel={cancel}>
      <p>These changes apply only to your Prism3D profile, not to Prusa Connect.</p>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (!disabled) save({ name: name.trim(), location: location.trim() || null, buddy_camera: camera.change });
        }}
      >
        <Field label="Name" value={name} onChange={(event) => setName(event.target.value)} required maxLength={256} />
        <Field
          label="Location"
          value={location}
          onChange={(event) => setLocation(event.target.value)}
          maxLength={locationMaxLength}
        />
        {camera.field}
        {notice && <Banner>{notice}</Banner>}
        <div className="actions">
          <Button type="button" variant="secondary" onClick={cancel} disabled={busy}>
            Cancel
          </Button>
          <Button type="submit" disabled={disabled}>
            {busy ? "Saving…" : "Save changes"}
          </Button>
        </div>
      </form>
    </SettingsDialog>
  );
}
