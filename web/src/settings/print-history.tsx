import { useId } from "react";
import { Banner, Button, Select } from "../ui";
import { useSectionAvailability } from "./availability";
import { SettingsHeading } from "./heading";
import { type Threshold, thresholds, useRecordingPolicy } from "./recording-policy";
import "./printer-settings.css";

function useThreshold() {
  const { policy, save } = useRecordingPolicy();
  const current = policy.data;
  const busy = policy.isFetching || save.isPending || policy.isError;
  function change(threshold: Threshold) {
    if (!current || busy || current.threshold === threshold) return;
    save.mutate({ threshold, revision: current.revision });
  }
  return { policy, save, current, busy, change };
}

export function PrintHistorySettings() {
  const { policy, save, current, busy, change } = useThreshold();
  const heading = useId();
  const hint = useId();
  useSectionAvailability("printHistory", current === null);
  if (current === null) return null;

  return (
    <section className="settings-card printer-settings" aria-labelledby={heading}>
      <SettingsHeading title="Print history" scope="Workshop" id={heading} />
      <p className="printer-settings-controls">
        <a className="streaming-settings-link" href="/timelapses?view=settings">
          Timelapse capture settings
        </a>
      </p>
      {policy.isPending && <p role="status">Loading the recording threshold…</p>}
      {policy.isError && (
        <>
          <Banner code="read_failed">
            Could not read the current recording threshold. Try again before making changes.
          </Banner>
          <Button type="button" variant="secondary" disabled={policy.isFetching} onClick={() => void policy.refetch()}>
            Try again
          </Button>
        </>
      )}
      {save.isError && <Banner code="save_failed">Could not save the recording threshold. Try again.</Banner>}
      {save.data === "changed" && !policy.isError && (
        <Banner code="changed">The recording threshold changed elsewhere. Review it before trying again.</Banner>
      )}
      {current && (
        <>
          <div className="printer-settings-controls">
            <Select
              label="Record a print at"
              aria-describedby={hint}
              value={current.threshold}
              disabled={busy}
              onChange={(event) => change(event.target.value as Threshold)}
            >
              {Object.entries(thresholds).map(([value, label]) => (
                <option key={value} value={value}>
                  {label}
                </option>
              ))}
            </Select>
          </div>
          <p className="hint printer-settings-help" id={hint}>
            Applies to new jobs only. First filament flow requires measured extrusion from Moonraker, not heating or
            estimates. For Bambu or PrusaLink printers, choose printer acceptance or successful completion.
          </p>
        </>
      )}
    </section>
  );
}
