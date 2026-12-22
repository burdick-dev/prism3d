import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import { type Choice, choices } from "../data/assignment";
import { guidance, validHours, validTemperature } from "../data/assisted";
import { type Session, useDryerChange } from "../data/automatic-drying";
import { dayAndTime } from "../data/drying";
import { listedText } from "../data/spool-names";
import { usePlaces } from "../data/use-places";
import { SpoolSearch } from "../places/assign-spool";
import { SpoolDialog } from "../spool-page/dialog";

type Props = { code: string; name: string; detected?: Session | undefined; failed: boolean; close: () => void };
const label = ({ chip }: Choice) => listedText(chip.color?.name, chip.code);

/** Figma 1122:45784 / 1122:49192. This picker never writes a placement. */
export function PlanSession({ code, name, detected, failed, close }: Props) {
  const { value, error } = usePlaces();
  const [selected, setSelected] = useState<string[]>([]);
  const [targets, setTargets] = useState(false);
  const change = useDryerChange(code, close);
  const all = value ? choices(value, null, "") : [];
  const picked = all.filter(({ chip }) => selected.includes(chip.code));
  const unavailable = failed || Boolean(error) || picked.length !== selected.length;
  return (
    <SpoolDialog title="Plan a drying session" detail={name} className="automatic" onClose={change.close}>
      {unavailable && <Banner>Stock or session details changed. Close and reopen to check them.</Banner>}
      {targets ? (
        <SetTargets {...{ picked, detected, change, unavailable }} back={() => setTargets(false)} />
      ) : (
        <ChooseSpools
          {...{ picked, selected, setSelected, close }}
          disabled={!value || unavailable}
          next={() => setTargets(true)}
        />
      )}
      {change.error && <Banner>{change.error}</Banner>}
    </SpoolDialog>
  );
}

type PickProps = {
  picked: Choice[];
  selected: string[];
  setSelected: (codes: string[]) => void;
  disabled: boolean;
  next: () => void;
  close: () => void;
};

function ChooseSpools({ picked, selected, setSelected, disabled, next, close }: PickProps) {
  const { value } = usePlaces();
  const [picking, setPicking] = useState(false);
  const [query, setQuery] = useState("");
  return (
    <>
      <p>Choosing a spool does not move it. Its place in inventory stays as it is.</p>
      {picked.map((item) => (
        <div className="session-fact" key={item.chip.code}>
          <strong>{label(item)}</strong>
          {item.from}
          <button
            type="button"
            className="text-link"
            aria-label={`Remove ${label(item)}`}
            onClick={() => setSelected(selected.filter((code) => code !== item.chip.code))}
          >
            Remove
          </button>
        </div>
      ))}
      <div className="spool-actions">
        <button type="button" className="pill secondary" onClick={close}>
          Cancel
        </button>
        <button type="button" className="pill secondary" disabled={disabled} onClick={() => setPicking(true)}>
          Add a spool
        </button>
        <button type="button" className="pill primary" disabled={disabled || !picked.length} onClick={next}>
          Continue
        </button>
      </div>
      {picking && value && (
        <SpoolSearch
          title="Add a spool to this session"
          detail="Choose a spool to dry. This will not move it."
          {...{ query, setQuery }}
          shown={choices(value, null, query).filter(({ chip }) => !selected.includes(chip.code))}
          choose={({ chip }) => {
            setSelected([...selected, chip.code]);
            setPicking(false);
            setQuery("");
          }}
          close={() => setPicking(false)}
        />
      )}
    </>
  );
}

type TargetsProps = {
  picked: Choice[];
  detected?: Session | undefined;
  change: ReturnType<typeof useDryerChange>;
  unavailable: boolean;
  back: () => void;
};

function MaterialGuidance({ picked }: { picked: Choice[] }) {
  const { values, suggestion, missing } = guidance(picked);
  return (
    <>
      <div className="session-fact">
        <small>Material guidance</small>
        {picked.map((item, index) => {
          const dry = values[index];
          return (
            <span key={item.chip.code}>
              {label(item)} · {dry ? `${dry.temperature} °C for ${dry.hours} h` : "No complete drying guidance"}
            </span>
          );
        })}
      </div>
      {suggestion ? (
        <p>Suggested from the material guidance for these spools. Change either value if you need to.</p>
      ) : (
        <Banner code={missing ? "guidance_incomplete" : "guidance_differs"}>
          {missing
            ? "Drying guidance is incomplete. No values are suggested. Enter targets yourself."
            : "These spools have different drying guidance, so no values are suggested. A setting that suits one may harm another. Enter targets yourself, or dry them separately."}
        </Banner>
      )}
    </>
  );
}

function SetTargets({ picked, detected, change, unavailable, back }: TargetsProps) {
  const { suggestion } = guidance(picked);
  const [invalid, setInvalid] = useState({ temperature: false, hours: false });
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const target_temperature_celsius = Number(data.get("temperature"));
    const target_hours = Number(String(data.get("hours")).replace(",", "."));
    const errors = { temperature: !validTemperature(target_temperature_celsius), hours: !validHours(target_hours) };
    setInvalid(errors);
    if (errors.temperature || errors.hours || unavailable || change.blocked) return;
    change.save({
      plan: {
        spools: picked.map(({ chip }) => chip.code),
        target_temperature_celsius,
        target_hours,
        detected_id: detected?.id,
      },
    });
  };
  return (
    <>
      {detected && (
        <div className="session-fact">
          <small>Detected run</small>
          The plan is added to the run already being recorded. It stays one session, starting at{" "}
          {dayAndTime(detected.started_at)}.
        </div>
      )}
      <MaterialGuidance picked={picked} />
      <form className="spool-form" onSubmit={submit} noValidate>
        <TargetFields {...{ suggestion, invalid }} />
        <p>Set and start the dryer yourself. Filament only records the session.</p>
        <div className="spool-actions">
          <button type="button" className="pill secondary" disabled={change.busy} onClick={back}>
            Back
          </button>
          <button type="submit" className="pill primary" disabled={change.blocked || unavailable}>
            {detected ? "Add plan to this run" : "Start session"}
          </button>
        </div>
      </form>
    </>
  );
}

type Fields = {
  suggestion: ReturnType<typeof guidance>["suggestion"];
  invalid: { temperature: boolean; hours: boolean };
};

function TargetFields({ suggestion, invalid }: Fields) {
  return (
    <>
      <label>
        Target temperature (°C)
        <input
          name="temperature"
          inputMode="numeric"
          placeholder="1 to 150"
          defaultValue={suggestion?.temperature}
          aria-invalid={invalid.temperature}
        />
      </label>
      {invalid.temperature && <Banner>Enter a temperature from 1 to 150 °C.</Banner>}
      <label>
        Target duration (hours)
        <input
          name="hours"
          inputMode="decimal"
          placeholder="Up to 168, for example 4.5"
          defaultValue={suggestion?.hours}
          aria-invalid={invalid.hours}
        />
      </label>
      {invalid.hours && <Banner>Enter hours above 0, up to 168. Decimals are allowed, for example 4.5.</Banner>}
    </>
  );
}
