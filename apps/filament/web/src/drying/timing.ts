import { html } from "lit";
import { live } from "lit/directives/live.js";
import { validHours, validTemperature } from "../data/assisted";
import { localInput, type Timing } from "../data/drying";
import type { Changed } from "../data/spool-changes";
import { dryingClass, fieldClass, inputClass } from "./styles";

/** Accept one whole value with optional unit, never discard stray characters. */
function numberIn(text: string) {
  const match = /^\s*(\d+(?:[.,]\d+)?)\s*(?:°\s*c?|c|h)?\s*$/i.exec(text);
  return match?.[1] ? Number(match[1].replace(",", ".")) : null;
}

export function readTiming(temperature: string, hours: string, started: string): Changed<Timing> {
  const degrees = numberIn(temperature);
  if (degrees === null || !Number.isInteger(degrees)) return { ok: false, error: "Type the temperature in whole °C." };
  if (!validTemperature(degrees)) return { ok: false, error: "Type a temperature from 1 to 150 °C." };
  const length = numberIn(hours);
  if (length === null || length <= 0) return { ok: false, error: "Type how long it dried, in hours." };
  if (!validHours(length)) return { ok: false, error: "Type how long it dried, up to 168 h." };
  const start = new Date(started);
  if (Number.isNaN(start.getTime())) return { ok: false, error: "Type when it started." };
  return { ok: true, value: { temperature_celsius: degrees, hours: length, started_at: start.toISOString() } };
}

export function inputValue(event: Event) {
  const target = event.currentTarget;
  return target instanceof HTMLInputElement || target instanceof HTMLSelectElement ? target.value : "";
}

type Field = {
  label: string;
  value: string;
  change: (value: string) => void;
  inputMode?: string;
  placeholder?: string;
};

function timingInput({ label, value, change, inputMode, placeholder }: Field) {
  return html`<label class=${fieldClass}><span>${label}</span>
    ${
      inputMode
        ? html`<input class=${inputClass} inputmode=${inputMode} placeholder=${placeholder ?? ""} .value=${live(value)}
          @input=${(event: Event) => change(inputValue(event))}>`
        : html`<input class=${inputClass} type="datetime-local" .value=${live(value)} @input=${(event: Event) => change(inputValue(event))}>`
    }
  </label>`;
}

type TimingFields = {
  temperature: string;
  hours: string;
  started: string;
  setTemperature(value: string): void;
  setHours(value: string): void;
  setStarted(value: string): void;
};

export function timingFields(fields: TimingFields) {
  return html`<div class=${dryingClass("timing", "drying-timing")}>
    ${timingInput({ label: "Temperature", value: fields.temperature, inputMode: "numeric", placeholder: "°C", change: fields.setTemperature })}
    ${timingInput({ label: "Time", value: fields.hours, inputMode: "decimal", placeholder: "h", change: fields.setHours })}
    <div class=${dryingClass("started", "drying-started")}>${timingInput({ label: "Started", value: fields.started, change: fields.setStarted })}</div>
  </div>`;
}

/** Unedited instants keep their exact offset and precision. */
export function sessionTime(label: string, value: string | null, change: (value: string) => void) {
  return html`<label class=${dryingClass("session-label", fieldClass)}><span>${label}</span>
    <input class=${dryingClass("session-input", inputClass)} type="datetime-local" step="1" .value=${live(value ? localInput(value, true) : "")}
      @input=${(event: Event) => {
        const date = new Date(inputValue(event));
        change(Number.isNaN(date.valueOf()) ? "" : date.toISOString());
      }}>
  </label>`;
}
