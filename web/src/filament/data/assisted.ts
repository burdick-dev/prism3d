import { useEffect, useState } from "react";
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
export function guidance(spools: Choice[]) {
  const values = spools.map(guidanceOf);
  const first = values[0];
  const missing = values.includes(null);
  const conflict = values.some(
    (item) => item && (item.temperature !== first?.temperature || item.hours !== first?.hours),
  );
  const suggestion = missing || conflict ? null : first;
  return { values, missing, suggestion };
}

export function targetText(plan: Targets) {
  if (!plan.target_seconds) return "None recorded";
  return `${plan.target_temperature_celsius} °C for ${elapsed(plan.target_seconds)}`;
}

export function peakText(value: number) {
  return `${Number(value.toFixed(1))} °C · Linked temperature sensor`;
}

export function duration(session: Session) {
  const end = session.ended_at ? Date.parse(session.ended_at) : Date.now();
  return elapsed((end - Date.parse(session.started_at)) / 1000);
}

/** Compute from the persisted instant, not a counter that pauses in a background tab. */
export function useProgress(session: Session) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (session.ended_at) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [session.ended_at]);
  const end = session.ended_at ? Date.parse(session.ended_at) : now;
  const seconds = Math.max(0, Math.floor((end - Date.parse(session.started_at)) / 1000));
  return { actual: elapsed(seconds), remaining: (session.target_seconds ?? 0) - seconds };
}
