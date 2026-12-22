import { type FormEvent, useState } from "react";
import { appHref } from "../../app-path";
import { Banner } from "../../ui";
import { type Detection, type Dryer, useDryerChange } from "../data/automatic-drying";
import { SpoolDialog } from "../spool-page/dialog";

const fields = [
  ["start_watts", "Start at or above (W)"],
  ["start_seconds", "Confirm start after (seconds)"],
  ["standby_watts", "Standby at or below (W)"],
  ["stop_seconds", "Confirm finish after (seconds)"],
] as const;
const defaults: Detection = { start_watts: 40, start_seconds: 120, standby_watts: 5, stop_seconds: 900 };

function checked(form: FormData): Detection | string {
  const number = (key: keyof Detection) => {
    const text = String(form.get(key)).trim().replace(",", ".");
    return /^\d+(\.\d+)?$/.test(text) ? Number(text) : Number.NaN;
  };
  const start_watts = number("start_watts");
  const standby_watts = number("standby_watts");
  if (!(standby_watts >= 0 && standby_watts < start_watts && start_watts <= 100000)) {
    return "Use 0 to 100000 W. Start must be higher than standby.";
  }
  const start_seconds = number("start_seconds");
  const stop_seconds = number("stop_seconds");
  if (![start_seconds, stop_seconds].every((n) => Number.isInteger(n) && n >= 1 && n <= 86400)) {
    return "Use whole seconds from 1 to 86400 for both confirmation periods.";
  }
  return { start_watts, standby_watts, start_seconds, stop_seconds };
}

type Props = { code: string; name: string; dryer: Dryer; failed: boolean; close: () => void };

export function DetectionDialog({ code, name, dryer, failed, close }: Props) {
  const { config, meter_name, power_linked } = dryer;
  const [enable, setEnable] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [invalid, setInvalid] = useState("");
  const change = useDryerChange(code, close);
  const active = dryer.sessions.some((session) => session.status === "active");
  const detail = [name, config ? "On" : "Off", active ? "recording a session" : meter_name].filter(Boolean).join(" · ");
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const result = checked(new FormData(event.currentTarget));
    if (typeof result === "string") return setInvalid(result);
    setInvalid("");
    change.save({ config: result });
  };
  const canEdit = !active && !failed;
  const showForm = canEdit && power_linked && (config || enable);
  const error = invalid || change.error;
  return (
    <SpoolDialog title="Automatic detection" detail={detail} className="automatic" onClose={change.close}>
      {failed && <Banner>Settings may be out of date. Close and reopen to try again.</Banner>}
      {active && <Banner>Detection settings cannot be changed or turned off until this session finishes.</Banner>}
      {!canEdit &&
        config &&
        fields.map(([key, label]) => (
          <div key={key} className="session-fact">
            <small>{label}</small>
            {config[key]}
          </div>
        ))}
      {canEdit && !showForm && <Explanation dryer={dryer} />}
      {confirm && canEdit && config ? (
        <>
          <p>Turn off automatic detection? Recorded sessions stay in history. This does not switch the dryer off.</p>
          <div className="spool-actions">
            <button type="button" className="pill secondary" disabled={change.busy} onClick={() => setConfirm(false)}>
              Cancel
            </button>
            <button
              type="button"
              className="pill primary"
              disabled={change.blocked}
              onClick={() => change.save({ config: null })}
            >
              Turn off detection
            </button>
          </div>
        </>
      ) : (
        <>
          {showForm ? (
            <DetectionForm config={config ?? defaults} submit={submit} change={change} />
          ) : (
            <div className="spool-actions">
              <button type="button" className="pill secondary" onClick={change.close}>
                Close
              </button>
              {canEdit && power_linked && (
                <button type="button" className="pill primary" onClick={() => setEnable(true)}>
                  Turn on detection
                </button>
              )}
            </div>
          )}
          {config && canEdit && (
            <button
              type="button"
              className="text-link"
              disabled={change.blocked}
              onClick={() => {
                setInvalid("");
                setConfirm(true);
              }}
            >
              Turn off detection
            </button>
          )}
        </>
      )}
      {error && <Banner>{error}</Banner>}
    </SpoolDialog>
  );
}

function Explanation({ dryer }: { dryer: Dryer }) {
  return (
    <>
      <p>
        Filament records a session when this dryer draws sustained power. It only reads the meter. It never switches the
        dryer on or off.
      </p>
      {dryer.power_linked ? (
        <div className="session-fact">
          <small>Meter</small>
          {dryer.meter_name ?? "Linked meter"} · power in watts
        </div>
      ) : (
        <p>
          Link a power meter in <a href={appHref("/settings")}>Settings → General → Home Assistant</a>.
        </p>
      )}
    </>
  );
}

type FormProps = {
  config: Detection;
  submit: (event: FormEvent<HTMLFormElement>) => void;
  change: ReturnType<typeof useDryerChange>;
};

function DetectionForm({ config, submit, change }: FormProps) {
  return (
    <form className="spool-form" onSubmit={submit} noValidate>
      {fields.map(([key, label]) => (
        <label key={key}>
          <span>{label}</span>
          <input
            name={key}
            inputMode={key.endsWith("watts") ? "decimal" : "numeric"}
            defaultValue={config[key]}
            disabled={change.busy}
          />
        </label>
      ))}
      <p>
        Periods are whole seconds, from 1 to 86400. A spike shorter than the start period is ignored. A heater pause
        shorter than the finish period stays in the same session. Energy in kWh is recorded when the meter reports it;
        it is not a threshold.
      </p>
      <div className="spool-actions">
        <button type="button" className="pill secondary" disabled={change.busy} onClick={change.close}>
          Cancel
        </button>
        <button type="submit" className="pill primary" disabled={change.blocked}>
          Save detection
        </button>
      </div>
    </form>
  );
}
