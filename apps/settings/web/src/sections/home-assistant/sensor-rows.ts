import { html, nothing, type TemplateResult } from "lit";
import type { SensorAction } from "./sensor-editor";
import type { SavedSensor, SensorStore } from "./sensor-store";
import { roleLabel, type SensorType, sensorTypes } from "./sensors";
import { banner, failureOf } from "./view";

type RowAction = "edit" | "remove";
type Rows = {
  store: SensorStore;
  configured: boolean;
  testing: boolean;
  open: (event: Event, kind: RowAction, sensor: SavedSensor) => void;
};

export const notConfigured = { configured: false, canAdd: false, testing: false };
export type SensorControls = typeof notConfigured;

type Panel = {
  controls: SensorControls;
  types: readonly SensorType[];
  stores: Record<SensorType, SensorStore>;
  action: SensorAction | null;
  notice: string | null;
  problem: string | null;
  open: (event: Event, action: SensorAction) => void;
  editor: () => TemplateResult | typeof nothing;
};

export function sensorsPanel({ controls, types, stores, action, notice, problem, open, editor }: Panel) {
  const { configured, canAdd, testing } = controls;
  const feedback = notice ? html`<p role="status">${notice}</p>` : problem ? banner(problem) : nothing;
  if (!types.length || (!configured && !stores.climate.hasBindings && !action)) return feedback;
  return html`<section class="ha-sensors settings-page-ha-sensors" aria-label="Sensors">
    <div class="ha-row settings-page-ha-row">
      <h3 class="settings-page-ha-sensor-heading" tabindex="-1">Sensors</h3>
      ${canAdd ? addButton(types[0], testing, open) : nothing}
    </div>
    ${feedback}
    ${types.map((type) =>
      sensorRows({
        store: stores[type],
        configured,
        testing,
        open: (event, kind, sensor) => open(event, { kind, sensor }),
      }),
    )}
    ${editor()}
  </section>`;
}

function addButton(type: SensorType | undefined, testing: boolean, open: Panel["open"]) {
  if (!type) return nothing;
  return html`<button class="ha-add-sensor settings-page-ha-primary" type="button" ?disabled=${testing}
    @click=${(event: Event) => open(event, { kind: "add", type, query: "", picked: null, sourceNotice: null })}>
    Add sensor
  </button>`;
}

function sensorRows(rows: Rows) {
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
