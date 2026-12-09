import { useState } from "react";
import { Button } from "../../ui";
import { clockAt, duration, took } from "../data/card-text";
import type { Printer, Reach } from "../data/printers";
import type { Outcome } from "../data/requests";

/** A job that ended and is still on the plate: finished, stopped by a person, or failed. */
export function isEnded(state: Reach): state is "finished" | "stopped" | "failed" {
  return state === "finished" || state === "stopped" || state === "failed";
}

/**
 * When and where an ended job stopped (Figma, Event workflows): "Done at 19:52" with how long it
 * took; "Stopped at layer 112" or "Failed at layer 112" with the time. Only what the printer
 * reported and Prism3D saw is said: a job that ended while Prism3D was not watching has no time.
 */
export function EndedHeadline({ printer, state }: { printer: Printer; state: "finished" | "stopped" | "failed" }) {
  const at = printer.job_ended_at;
  const layer = printer.details?.layer;
  if (state === "finished") {
    if (at == null) return null;
    return (
      <p className="job-left">
        <strong>Done at {clockAt(at)}</strong>
        {printer.print_duration ? <span>took {duration(printer.print_duration)}</span> : null}
      </p>
    );
  }
  const verb = state === "stopped" ? "Stopped" : "Failed";
  if (layer != null && layer > 0) {
    return (
      <p className="job-left">
        <strong>
          {verb} at layer {layer}
        </strong>
        {at != null ? <span>{clockAt(at)}</span> : null}
      </p>
    );
  }
  if (at == null) return null;
  return (
    <p className="job-left">
      <strong>
        {verb} at {clockAt(at)}
      </strong>
    </p>
  );
}

/** Under an ended job's name: how long a stopped job ran, or how long a finished one took when the headline has no time. */
export function endedDetail(printer: Printer, state: "finished" | "stopped" | "failed") {
  const ran = printer.print_duration;
  if (!ran) return null;
  if (state === "stopped") return `Ran ${duration(ran)}`;
  if (state === "finished" && printer.job_ended_at == null) return took(ran);
  return null;
}

/**
 * "Clear the plate before the next print" and Plate cleared (Figma, Event workflows). Pressing it
 * returns the card to Idle; a refusal shows under it.
 */
export function PlatePrompt({ onPlateCleared }: { onPlateCleared: () => Promise<Outcome> }) {
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  async function clear() {
    setBusy(true);
    setNotice(null);
    const outcome = await onPlateCleared();
    setBusy(false);
    if (!outcome.ok) setNotice(outcome.notice);
  }
  return (
    <div className="plate-prompt">
      <p>Clear the plate before the next print</p>
      <Button type="button" disabled={busy} aria-busy={busy} onClick={() => void clear()}>
        Plate cleared
      </Button>
      {notice ? <p role="alert">{notice}</p> : null}
    </div>
  );
}
