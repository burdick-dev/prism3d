import type { Choice } from "./assignment";
import type { Session, Targets } from "./automatic-drying";
import { elapsed } from "./drying";

export function validTemperature(value: number) {
  return Number.isInteger(value) && value >= 1 && value <= 150;
}

export function validHours(value: number) {
  return value > 0 && value <= 168;
}

function guidanceOf({ chip }: Choice) {
  const dry = chip.filament?.drying;
  if (!dry?.temperature || !dry.hours || !validTemperature(dry.temperature) || !validHours(dry.hours)) return null;
  return { temperature: dry.temperature, hours: dry.hours };
}

/** Historical entry suggestions can combine values. Never do that for a live plan. */
export function guidance(spools: readonly Choice[]) {
  const values = spools.map(guidanceOf);
  const first = values[0];
  const missing = values.includes(null);
  const conflict = values.some(
    (item) => item && (item.temperature !== first?.temperature || item.hours !== first?.hours),
  );
  return { values, missing, suggestion: missing || conflict ? null : first };
}

export function targetText(plan: Targets) {
  if (!plan.target_seconds) return "None recorded";
  return `${plan.target_temperature_celsius} °C for ${elapsed(plan.target_seconds)}`;
}

export function peakText(value: number) {
  return `${Number(value.toFixed(1))} °C · Linked temperature sensor`;
}

/** Compute from the persisted instant, not a counter that pauses in a background tab. */
export function progress(session: Session, now = Date.now()) {
  const end = session.ended_at ? Date.parse(session.ended_at) : now;
  const seconds = Math.max(0, Math.floor((end - Date.parse(session.started_at)) / 1000));
  return { actual: elapsed(seconds), remaining: (session.target_seconds ?? 0) - seconds };
}
