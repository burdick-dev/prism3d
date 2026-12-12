import type { Timing } from "../data/drying";
import type { Changed } from "../data/spool-changes";

/** The service's limits, so the dialog says so before it sends (and before Ended is worked out). */
const HOTTEST = 150;
const LONGEST_HOURS = 168;

/**
 * "50 °C" or "50" → 50; "8 h", "4,5" → 4.5. Null for anything else, such as "-6" or "4..5": the
 * whole text must be one number, so no stray character is dropped into a different one.
 */
const numberIn = (text: string) => {
  const match = /^\s*(\d+(?:[.,]\d+)?)\s*(?:°\s*c?|c|h)?\s*$/i.exec(text);
  return match?.[1] ? Number(match[1].replace(",", ".")) : null;
};

/**
 * What the person typed, read as a run's timing, or why it can't be. `started` is a
 * datetime-local value, or the instant itself while the person has not changed it.
 */
export function readTiming(temperature: string, hours: string, started: string): Changed<Timing> {
  const degrees = numberIn(temperature);
  if (degrees === null || !Number.isInteger(degrees)) return { ok: false, error: "Type the temperature in whole °C." };
  if (degrees < 1 || degrees > HOTTEST) return { ok: false, error: `Type a temperature from 1 to ${HOTTEST} °C.` };
  const length = numberIn(hours);
  if (length === null || length <= 0) return { ok: false, error: "Type how long it dried, in hours." };
  if (length > LONGEST_HOURS) return { ok: false, error: `Type how long it dried, up to ${LONGEST_HOURS} h.` };
  const start = new Date(started);
  if (Number.isNaN(start.getTime())) return { ok: false, error: "Type when it started." };
  return { ok: true, value: { temperature_celsius: degrees, hours: length, started_at: start.toISOString() } };
}

/**
 * Temperature, Time and Started (Figma 160:2724): one row on a laptop; on a phone Started takes its
 * own row (211:3167).
 */
export function TimingFields({
  temperature,
  hours,
  started,
  onTemperature,
  onHours,
  onStarted,
}: {
  temperature: string;
  hours: string;
  started: string;
  onTemperature: (value: string) => void;
  onHours: (value: string) => void;
  onStarted: (value: string) => void;
}) {
  return (
    <div className="drying-timing">
      <label>
        <span>Temperature</span>
        <input
          inputMode="numeric"
          value={temperature}
          placeholder="°C"
          onChange={(event) => onTemperature(event.target.value)}
        />
      </label>
      <label>
        <span>Time</span>
        <input inputMode="decimal" value={hours} placeholder="h" onChange={(event) => onHours(event.target.value)} />
      </label>
      <label className="drying-started">
        <span>Started</span>
        <input type="datetime-local" value={started} onChange={(event) => onStarted(event.target.value)} />
      </label>
    </div>
  );
}
