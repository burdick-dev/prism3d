import { html, nothing } from "lit";
import type { SavedSensor, SensorStore } from "./sensor-store";
import { roleLabel, sensorTypes } from "./sensors";
import { banner, failureOf } from "./view";

type RowAction = "edit" | "remove";
type Rows = {
  store: SensorStore;
  configured: boolean;
  testing: boolean;
  open: (event: Event, kind: RowAction, sensor: SavedSensor) => void;
};

export function sensorRows(rows: Rows) {
  const { store } = rows;
  const { current, type } = store;
  const error = failureOf(store.bindings.value);
  const targetsError = failureOf(store.destinations.value);
  const warning = error
    ? retryList(error, !!current, `Retry ${type} sensors`, () => store.bindings.retry())
    : targetsError && current?.length
      ? retryList(targetsError, !!store.targets, "Retry destinations", () => store.destinations.retry())
      : nothing;
  return html`${warning}${renderRows(rows)}`;
}

function retryList(error: Error, stale: boolean, label: string, retry: () => void) {
  return html`<div class="ha-panel settings-page-ha-panel">
    ${banner(stale ? `${error.message} The list may be out of date.` : error.message)}
    <button type="button" class="secondary settings-page-ha-secondary" @click=${retry}>${label}</button>
  </div>`;
}

function renderRows({ store, ...rows }: Rows) {
  const { current, targets, type } = store;
  if (!current) {
    return failureOf(store.bindings.value)
      ? nothing
      : html`<p class="hint settings-page-ha-hint">Loading ${type} sensors…</p>`;
  }
  if (!current.length) return html`<p class="hint settings-page-ha-hint">No ${type} sensors linked.</p>`;
  return html`<ul class="ha-saved-sensors settings-page-ha-saved-sensors">
    ${current.map((binding) => {
      const name = targets?.find((target) => target.id === binding.target)?.name;
      const destination = name ?? `${type === "power" ? "Printer" : "Place"} ${binding.target}`;
      return sensorRow({ ...rows, sensor: { type, binding, destination } });
    })}
  </ul>`;
}

function sensorRow({ sensor, configured, testing, open }: Omit<Rows, "store"> & { sensor: SavedSensor }) {
  const { type, binding, destination } = sensor;
  const roles = sensorTypes[type].roles.filter((role) => binding.entities[role]).map((role) => roleLabel[role]);
  return html`<li class="ha-row ha-saved-sensor settings-page-ha-row settings-page-ha-saved-sensor">
    <div>
      <p class="settings-page-ha-device-name">${binding.deviceName}</p>
      <p class="hint settings-page-ha-hint">${[destination, roles.join(", ")].filter(Boolean).join(" · ")}</p>
    </div>
    <div class="ha-sensor-actions settings-page-ha-sensor-actions">
      ${
        configured
          ? html`<button type="button" class="secondary settings-page-ha-secondary"
          aria-label=${`Edit ${binding.deviceName} for ${destination}`} ?disabled=${testing}
          @click=${(event: Event) => open(event, "edit", sensor)}>Edit</button>`
          : nothing
      }
      <button type="button" class="secondary settings-page-ha-secondary"
        aria-label=${`Remove ${binding.deviceName} from ${destination}`}
        @click=${(event: Event) => open(event, "remove", sensor)}>Remove</button>
    </div>
  </li>`;
}
