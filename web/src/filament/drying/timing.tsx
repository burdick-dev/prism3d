import type { Timing } from "../data/drying";
import type { Changed } from "../data/spool-changes";

/** "50 °C" or "50" → 50; "8 h", "4.5" → 4.5; null when it is not a number. */
const numberIn = (text: string) => {
  const value = Number.parseFloat(text.replace(",", ".").replace(/[^\d.]/g, ""));
  return Number.isFinite(value) ? value : null;
};

/** What the person typed, read as a run's timing, or why it can't be. */
export function readTiming(temperature: string, hours: string, started: string): Changed<Timing> {
  const degrees = numberIn(temperature);
  if (degrees === null || !Number.isInteger(degrees)) return { ok: false, error: "Type the temperature in whole °C." };
  const length = numberIn(hours);
  if (length === null || length <= 0) return { ok: false, error: "Type how long it dried, in hours." };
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
