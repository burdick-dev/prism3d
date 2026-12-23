import type { ReadValue } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import type { SavedSensor } from "./sensor-store";
import { type Device, type Discovery, rolesFor, type SensorType, searchDevices } from "./sensors";
import { banner, failureOf, inputValue } from "./view";

type Search = {
  id: string;
  type: SensorType;
  query: string;
  value: ReadValue<Discovery> | undefined;
  retry: () => void;
  onQuery: (query: string) => void;
  onPick: (device: Device, source: Discovery) => void;
};

export function search({ id, type, query, value, retry, onQuery, onPick }: Search) {
  const error = failureOf(value);
  if (error) return html`${banner(error.message)}${retryButton(retry)}`;
  if (value?.status !== "ready") return html`<p role="status">Loading devices…</p>`;
  const devices = searchDevices(value.data.devices, type, query);
  return html`<div class="field settings-page-ha-field">
      <label class="settings-page-ha-label" for=${id}>Search devices</label>
      <input class="settings-page-ha-input" id=${id} type="search" .value=${query} @input=${(event: Event) => onQuery(inputValue(event))}>
    </div>
    ${
      devices.length
        ? html`<ul class="ha-device-results settings-page-ha-results">${devices.map((device) => deviceRow(device, type, () => onPick(device, value.data)))}</ul>`
        : nothing
    }
    <p class="hint settings-page-ha-hint" role="status">${deviceCount(devices.length, query)}</p>`;
}

function deviceRow(device: Device, type: SensorType, pick: () => void) {
  const roles = rolesFor(device, type)
    .filter((role) => role.entities.length > 0)
    .map((role) => role.label)
    .join(", ");
  return html`<li>
    <button class="settings-page-ha-result" type="button" @click=${pick}>
      <span>${device.name}</span>
      <small class="hint settings-page-ha-hint">${[device.area, roles].filter(Boolean).join(" · ")}</small>
    </button>
  </li>`;
}

function deviceCount(count: number, query: string) {
  if (count === 0) return query.trim() ? "No matching devices." : "No compatible devices.";
  return `${count} compatible ${count === 1 ? "device" : "devices"}`;
}

export type EditDevice =
  | { kind: "ready"; device: Device; discovery: Discovery }
  | { kind: "loading" }
  | { kind: "error"; message: string; code: string };

export function editDevice(sensor: SavedSensor, value: ReadValue<Discovery> | undefined): EditDevice {
  const error = failureOf(value);
  if (error) return { kind: "error", message: error.message, code: "devices_unread" };
  if (value?.status !== "ready") return { kind: "loading" };
  const discovery = value.data;
  const { binding, type } = sensor;
  const saved = binding.source;
  if (saved && (saved.source !== discovery.source || saved.source_id !== discovery.source_id)) {
    return {
      kind: "error",
      message: "This sensor was linked to a different Home Assistant connection. Its saved binding is unchanged.",
      code: "different_source",
    };
  }
  const device = discovery.devices.find(({ id }) => id === binding.deviceId);
  return device && rolesFor(device, type).some(({ entities }) => entities.length)
    ? { kind: "ready", device, discovery }
    : {
        kind: "error",
        code: "device_unavailable",
        message:
          "The saved device is not available with compatible entities in Home Assistant. The sensor is still linked.",
      };
}

export function unavailableEdit(
  sensor: SavedSensor,
  result: Exclude<EditDevice, { kind: "ready" }>,
  retry: () => void,
  cancel: () => void,
) {
  return html`<p>${sensor.binding.deviceName} · ${sensor.destination}</p>
    ${result.kind === "error" ? banner(result.message, result.code) : html`<p role="status">Loading devices…</p>`}
    <div class="actions settings-page-ha-actions">
      <button type="button" class="secondary settings-page-ha-secondary" @click=${cancel}>Cancel</button>
      ${result.kind === "error" ? retryButton(retry) : nothing}
    </div>`;
}

function retryButton(retry: () => void) {
  return html`<button type="button" class="secondary settings-page-ha-secondary" @click=${retry}>Retry</button>`;
}
