import { useId } from "react";
import { type Calibration, hasCalibration, type PlateAction } from "./data";

const timing = {
  review: "Runs only when Production reviews a staged job, before you confirm. It does not run for slicer starts.",
  preparation: "Runs after the printer has started, while it reports preparation before layer one.",
};

function blockedReason(data: Calibration, hasDraft: boolean) {
  if (!hasCalibration(data)) return "Save a detection area and add an empty reference to enable automatic checks.";
  if (hasDraft) {
    return "Save or discard the calibration draft before changing this setting. Switch to Check plate and back to discard it.";
  }
  return undefined;
}

export function AutomaticCheck({
  data,
  action,
  hasDraft,
}: {
  data: Calibration;
  action: PlateAction;
  hasDraft: boolean;
}) {
  const help = useId();
  if (!data.trigger) return null;
  const blocked = blockedReason(data, hasDraft);

  return (
    <div className="card plate-automatic">
      <label className="plate-checkbox">
        <input
          type="checkbox"
          aria-describedby={help}
          checked={data.pre_print_enabled}
          disabled={action.busy || !!blocked}
          onChange={(event) => action.submit({ action: "automatic", enabled: event.target.checked })}
        />
        Check plate automatically before printing
      </label>
      <div id={help} className="hint">
        <p>{timing[data.trigger]}</p>
        <p>Advisory only. It does not pause or authorize printing or replace in-person inspection.</p>
        {blocked && <p>{blocked}</p>}
      </div>
    </div>
  );
}
