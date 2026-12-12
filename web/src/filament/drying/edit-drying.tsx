import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import { type DryingRun, editDrying, localInput, runEnd, runSpools, runTitle } from "../data/drying";
import { SpoolDialog } from "../spool-page/dialog";
import { readTiming, TimingFields } from "./timing";
import "./drying.css";

/**
 * Edit drying (Figma 213:3117): how hot, how long and when a typed run was. Its spools and its
 * dryer stay. Laptop only; a phone records drying but does not edit it.
 */
export function EditDrying({
  run,
  onSaved,
  onClose,
}: {
  run: DryingRun;
  /** Reads the runs again; the dialog stays open until it is done. */
  onSaved: () => void | Promise<void>;
  onClose: () => void;
}) {
  const [temperature, setTemperature] = useState(
    run.temperature_celsius === null ? "" : String(run.temperature_celsius),
  );
  // The exact hours and start, so saving a new temperature leaves them as they were. The start stays
  // the stored instant until it is changed: a local time can name two instants when clocks go back.
  const [hours, setHours] = useState(String(run.hours));
  const [started, setStarted] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const timing = readTiming(temperature, hours, started ?? run.started_at);
  const close = () => {
    if (!busy) onClose();
  };
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!timing.ok) return setError(timing.error);
    setBusy(true);
    const saved = await editDrying(run.id, timing.value);
    if (!saved.ok) {
      setBusy(false);
      return setError(saved.error);
    }
    // Still saving until the runs are read again, so none is edited from what it was before.
    await onSaved();
    onClose();
  };
  return (
    <SpoolDialog
      title="Edit drying"
      detail={`${runTitle(run)} · ${runSpools(run)}`}
      className="edit-drying"
      onClose={close}
    >
      <form className="spool-form" onSubmit={submit} noValidate>
        <TimingFields
          temperature={temperature}
          hours={hours}
          started={started ?? localInput(run.started_at)}
          onTemperature={setTemperature}
          onHours={setHours}
          onStarted={setStarted}
        />
        {timing.ok ? <p className="spool-note">Ended {runEnd(timing.value.started_at, timing.value.hours)}.</p> : null}
        {error ? <Banner>{error}</Banner> : null}
        <div className="spool-actions">
          <button type="button" className="pill secondary" disabled={busy} onClick={close}>
            Cancel
          </button>
          <button type="submit" className="pill primary" disabled={busy}>
            {busy ? "Saving…" : "Save"}
          </button>
        </div>
      </form>
    </SpoolDialog>
  );
}
