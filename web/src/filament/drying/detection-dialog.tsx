import { type FormEvent, Fragment, useState } from "react";
import { appHref } from "../../app-path";
import { Banner } from "../../ui";
import { type Detection, type Dryer, useDryerChange } from "../data/automatic-drying";
import { SpoolDialog } from "../spool-page/dialog";
import { ConfirmRemoval } from "./confirm-removal";

const fields = [
  ["start_watts", "Start at or above (W)"],
  ["start_seconds", "Confirm start after (seconds)"],
  ["standby_watts", "Standby at or below (W)"],
  ["stop_seconds", "Confirm finish after (seconds)"],
] as const;
const examples: Detection = { start_watts: 40, start_seconds: 120, standby_watts: 5, stop_seconds: 900 };
type Errors = Partial<Record<keyof Detection, string>>;

function thresholds(start: number, standby: number) {
  const errors: Errors = {};
  if (!(start > 0 && start <= 100000)) errors.start_watts = "Enter more than 0 and at most 100000 W.";
  if (!(standby >= 0 && standby < 100000)) errors.standby_watts = "Enter at least 0 and less than 100000 W.";
  else if (standby >= start) errors.standby_watts = "Standby must be lower than start.";
  return errors;
}

function checked(form: FormData) {
  const number = (key: keyof Detection) => {
    const text = String(form.get(key)).trim().replace(",", ".");
    return /^\d+(\.\d+)?$/.test(text) ? Number(text) : Number.NaN;
  };
  const start_watts = number("start_watts");
  const standby_watts = number("standby_watts");
  const errors = thresholds(start_watts, standby_watts);
  const start_seconds = number("start_seconds");
  const stop_seconds = number("stop_seconds");
  const valid = (n: number) => Number.isInteger(n) && n >= 1 && n <= 86400;
  if (!valid(start_seconds)) errors.start_seconds = "Enter whole seconds from 1 to 86400.";
  if (!valid(stop_seconds)) errors.stop_seconds = "Enter whole seconds from 1 to 86400.";
  return { errors, config: { start_watts, standby_watts, start_seconds, stop_seconds } };
}

type Props = { code: string; name: string; dryer: Dryer; failed: boolean; close: () => void };

function description(name: string, dryer: Dryer, active: boolean) {
  const status = dryer.config ? "On" : "Off";
  return [name, status, active ? "recording a session" : dryer.meter_name].filter(Boolean).join(" · ");
}

export function DetectionDialog({ code, name, dryer, failed, close }: Props) {
  const { config } = dryer;
  const [confirm, setConfirm] = useState(false);
  const change = useDryerChange(code, close);
  const active = dryer.sessions.some((session) => session.status === "active");
  const detail = description(name, dryer, active);
  if (active || failed) {
    return <ReadOnly {...{ detail, config, failed, active, close }} />;
  }
  if (confirm && config) {
    return (
      <ConfirmRemoval
        action="Turn off detection"
        detail={detail}
        change={change}
        cancel={() => setConfirm(false)}
        confirm={() => change.save({ config: null })}
      >
        Recorded sessions stay in history. This does not switch the dryer off.
      </ConfirmRemoval>
    );
  }
  return (
    <SpoolDialog title="Automatic detection" detail={detail} className="automatic" onClose={change.close}>
      <Setup dryer={dryer} change={change} />
      {config && (
        <button type="button" className="text-link" disabled={change.blocked} onClick={() => setConfirm(true)}>
          Turn off detection
        </button>
      )}
      {change.error && <Banner code={change.code}>{change.error}</Banner>}
    </SpoolDialog>
  );
}

type ReadOnlyProps = Pick<Props, "failed" | "close"> & { active: boolean; detail: string; config: Detection | null };

function ReadOnly({ detail, failed, active, config, close }: ReadOnlyProps) {
  return (
    <SpoolDialog title="Automatic detection" detail={detail} className="automatic" onClose={close}>
      {failed && <Banner>Settings may be out of date. Close and reopen to try again.</Banner>}
      {active && <Banner>Detection settings cannot be changed or turned off until this session finishes.</Banner>}
      {config &&
        fields.map(([key, label]) => (
          <div key={key} className="session-fact">
            <small>{label}</small>
            {config[key]}
          </div>
        ))}
      <button type="button" className="pill secondary" onClick={close}>
        Close
      </button>
    </SpoolDialog>
  );
}

function Setup({ dryer, change }: { dryer: Dryer; change: FormProps["change"] }) {
  const [enable, setEnable] = useState(false);
  if (dryer.power_linked && (dryer.config || enable)) {
    return <DetectionForm config={dryer.config} change={change} />;
  }
  return (
    <>
      <Explanation dryer={dryer} />
      <div className="spool-actions">
        <button type="button" className="pill secondary" onClick={change.close}>
          Close
        </button>
        {dryer.power_linked && (
          <button type="button" className="pill primary" onClick={() => setEnable(true)}>
            Turn on detection
          </button>
        )}
      </div>
    </>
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
  config: Detection | null;
  change: ReturnType<typeof useDryerChange>;
};

function DetectionForm({ config, change }: FormProps) {
  const [errors, setErrors] = useState<Errors>({});
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const result = checked(new FormData(event.currentTarget));
    setErrors(result.errors);
    if (!Object.keys(result.errors).length) change.save({ config: result.config });
  };
  return (
    <form className="spool-form" onSubmit={submit} noValidate>
      {fields.map(([key, label]) => (
        <Fragment key={key}>
          <label>
            <span>{label}</span>
            <input
              name={key}
              inputMode={key.endsWith("watts") ? "decimal" : "numeric"}
              defaultValue={config?.[key]}
              placeholder={`e.g. ${examples[key]}`}
              aria-invalid={Boolean(errors[key])}
              aria-describedby={errors[key] ? `error-${key}` : undefined}
              disabled={change.busy}
            />
          </label>
          {errors[key] && (
            <Banner code={key}>
              <span id={`error-${key}`}>{errors[key]}</span>
            </Banner>
          )}
        </Fragment>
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
