import { html, nothing } from "lit";
import type { Task } from "./task";

let nextId = 0;
export const spoolId = () => `filament-detail-${++nextId}`;

export function problem(message: string, code?: string, label?: string) {
  return html`<p class="banner error filament-spool-detail-error" role="alert" aria-label=${label ?? nothing}
    data-error=${code ?? nothing}>${message}</p>`;
}

export function taskProblem(task: Task) {
  return task.error ? problem(task.error.message, task.error.code) : nothing;
}

export function loading() {
  return html`<p class="quiet filament-spool-detail-note" role="status" aria-label="Loading">Loading…</p>`;
}

export function actions(
  close: () => void,
  action: string,
  waiting: string,
  task: Task,
  disabled = false,
  scope = "filament-spool-detail",
) {
  return html`<div class="spool-actions ${scope}-actions">
    <button type="button" class="pill secondary ${scope}-pill" ?disabled=${task.busy} @click=${close}>Cancel</button>
    <button type="submit" class="pill primary ${scope}-pill" ?disabled=${task.busy || disabled}>${task.busy ? waiting : action}</button>
  </div>`;
}

export function valueFrom(event: Event): string {
  const target = event.currentTarget;
  return target instanceof HTMLInputElement || target instanceof HTMLSelectElement ? target.value : "";
}

export function chip(label: string | number, on: boolean, select: () => void, scope = "filament-spool-detail") {
  return html`<button type="button" class="chip ${scope}-chip ${on ? "on" : ""}" aria-pressed=${on}
    @click=${select}>${label}</button>`;
}
