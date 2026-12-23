import { useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { LegacyModal as SettingsDialog } from "../../legacy-modal";
import { Banner, Button, Field } from "../../ui";
import { locationMaxLength } from "../data/requests";
import { type PrusaFleet, type PrusaPrinter, usePrusaAction } from "../data/use-prusa-fleet";
import { useBuddyCamera } from "../forms/buddy-camera";

type Props = {
  printer: PrusaPrinter;
  fleet: PrusaFleet;
  mode: "edit" | "remove";
  close: () => void;
  show: (printer: PrusaPrinter, mode: "local" | "remove") => void;
};

export function PrusaSettings(props: Props) {
  return props.mode === "remove" ? <Remove {...props} /> : <Edit {...props} />;
}

function Remove({ printer, fleet, close }: Props) {
  const { busy, run, notice } = usePrusaAction(printer, fleet);
  const linked = !!printer.local_id;
  return (
    <ConfirmDialog
      title={linked ? "Unlink Prusa Connect?" : `Remove ${printer.name}?`}
      confirm={linked ? "Unlink Prusa Connect" : "Remove printer"}
      busyConfirm="Removing…"
      notice={notice}
      busy={busy}
      onCancel={() => {
        if (!busy) close();
      }}
      onConfirm={() => run("remove")}
    >
      Remove this printer only from your profile. Your Prusa connection ({printer.connection}), shared printers and
      other profiles stay unchanged. Any private camera on this printer will be unlinked.
    </ConfirmDialog>
  );
}

function useCloudSnapshots(saved: boolean | undefined, busy: boolean) {
  const [draft, setDraft] = useState<boolean>();
  if (typeof saved !== "boolean") return {};
  return {
    change: draft === saved ? undefined : draft,
    field: (
      <Field
        type="checkbox"
        label="Prusa Connect snapshots"
        hint="Show the latest private photo on request. This is not live video and needs no camera IP."
        checked={draft ?? saved}
        disabled={busy}
        onChange={({ currentTarget }) => setDraft(currentTarget.checked === saved ? undefined : currentTarget.checked)}
      />
    ),
  };
}

function Edit({ printer, fleet, close, show }: Props) {
  const [name, setName] = useState(printer.name);
  const [location, setLocation] = useState(printer.location ?? "");
  const camera = useBuddyCamera(printer);
  const { busy, run, notice, code } = usePrusaAction(printer, fleet);
  const snapshots = useCloudSnapshots(printer.cloud_snapshots, busy);
  const disabled = busy || !name.trim() || camera.invalid;
  const linked = !!printer.local_id;
  return (
    <SettingsDialog
      className="prusa-edit"
      heading={linked ? "Manage Prusa Connect" : "Edit printer"}
      busy={busy}
      onCancel={close}
    >
      <ConnectionNote printer={printer} />
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (disabled) return;
          run(
            {
              name: name.trim(),
              location: location.trim() || null,
              buddy_camera: camera.change,
              cloud_snapshots: snapshots.change,
            },
            {
              onSuccess: (status) => {
                if (status === 204) close();
              },
            },
          );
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
        {snapshots.field}
        {notice && <Banner code={code}>{notice}</Banner>}
        <div className="actions">
          <Button type="button" variant="secondary" onClick={close} disabled={busy}>
            Cancel
          </Button>
          <Button type="submit" disabled={disabled}>
            {busy ? "Saving…" : "Save changes"}
          </Button>
        </div>
      </form>
      <ConnectionAction printer={printer} busy={busy} show={show} />
    </SettingsDialog>
  );
}

function ConnectionNote({ printer }: Pick<Props, "printer">) {
  return (
    <p>
      {printer.local_id
        ? `Connected via ${printer.connection}. Personal labels are used when the shared printer is removed.`
        : "These changes apply only to your Prism3D profile, not to Prusa Connect."}
    </p>
  );
}

function ConnectionAction({ printer, busy, show }: Pick<Props, "printer" | "show"> & { busy: boolean }) {
  if (printer.local_id)
    return (
      <button type="button" className="link danger" disabled={busy} onClick={() => show(printer, "remove")}>
        Unlink Prusa Connect
      </button>
    );
  return printer.can_add_local === true ? (
    <button type="button" className="link" disabled={busy} onClick={() => show(printer, "local")}>
      Add local connection
    </button>
  ) : null;
}
