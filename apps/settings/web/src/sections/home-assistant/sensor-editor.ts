import type { ReadValue } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { type Assignment, assignment } from "./assignment";
import type { BindingAction } from "./binding-api";
import { confirmation, dialog } from "./dialog";
import { editDevice, search, unavailableEdit } from "./discovery-view";
import type { SavedSensor, SensorStore } from "./sensor-store";
import { type Device, type Discovery, type SensorType, type Source, sensorTypes } from "./sensors";
import { banner, dataOf } from "./view";

export type Add = {
  kind: "add";
  type: SensorType;
  query: string;
  picked: { device: Device; source: Source } | null;
  sourceNotice: string | null;
};

export type SensorAction = Add | { kind: "edit" | "remove"; sensor: SavedSensor };
export type SearchUpdate = Partial<Pick<Add, "type" | "query" | "picked" | "sourceNotice">>;

const completion = { add: "Sensor added.", edit: "Sensor updated.", remove: "Sensor removed." };
export const completed = (kind: SensorAction["kind"]) => completion[kind];

type Editor = {
  id: string;
  ingress: boolean;
  types: readonly SensorType[];
  stores: Record<SensorType, SensorStore>;
  discovery: ReadValue<Discovery> | undefined;
  action: SensorAction;
  draft: Assignment;
  busy: boolean;
  error: string | null;
  cancel: () => void;
  retry: () => void;
  updateSearch: (action: Add, changes: SearchUpdate) => void;
  change: (draft: Partial<Assignment>) => void;
  write: (type: SensorType, command: BindingAction) => void;
};

export function sensorEditor(editor: Editor) {
  const { action, id, busy, error, cancel, write } = editor;
  if (action.kind === "add") return add(editor, action);
  const { sensor } = action;
  if (action.kind === "edit") return edit(editor, sensor);
  return confirmation(
    `${id}-remove`,
    "Remove sensor",
    `Unlink ${sensor.binding.deviceName} from ${sensor.destination}? The device in Home Assistant is not changed.`,
    busy,
    error,
    cancel,
    () => write(sensor.type, { kind: "remove", binding: sensor.binding }),
  );
}

function add(editor: Editor, action: Add) {
  const { picked } = action;
  const { id, cancel, ingress, discovery, types } = editor;
  const source = dataOf(discovery)?.source;
  const title = picked ? "Choose compatible entities" : "Find a Home Assistant device";
  return dialog(
    `${id}-add`,
    title,
    "dialog",
    cancel,
    html`
    <p>${addInstructions(!!picked, types.includes("power"))}</p>
    <div class="ha-panel settings-page-ha-panel">
      <h3 class="settings-page-ha-sensor-heading">Add sensor</h3>
      ${action.sourceNotice ? banner(action.sourceNotice) : nothing}
      ${!ingress && source ? html`<p class="hint settings-page-ha-hint">Home Assistant: <span>${source}</span></p>` : nothing}
      ${types.length > 1 ? typePicker(editor, action) : nothing}
      ${
        picked
          ? renderAssignment(editor, action.type, picked.device, picked.source, undefined, () =>
              editor.updateSearch(action, { picked: null }),
            )
          : deviceSearch(editor, action)
      }
    </div>
    ${picked ? nothing : html`<p class="hint settings-page-ha-hint">Each result groups readings from one device. Only compatible entities appear in the next step.</p>`}
  `,
  );
}

function typePicker({ busy, types, updateSearch }: Editor, action: Add) {
  return html`<fieldset class="chips settings-page-ha-chips" aria-label="Sensor type" ?disabled=${busy}>
    ${types.map(
      (
        type,
      ) => html`<button type="button" class=${`chip settings-page-ha-chip${type === action.type ? " current" : ""}`}
        aria-pressed=${type === action.type}
        @click=${() => {
          if (type !== action.type) updateSearch(action, { type, picked: null });
        }}>${sensorTypes[type].label}</button>`,
    )}
  </fieldset>`;
}

function deviceSearch({ id, discovery, retry, updateSearch, cancel }: Editor, action: Add) {
  return html`${search({
    id: `${id}-search`,
    type: action.type,
    query: action.query,
    value: discovery,
    retry,
    onQuery: (query) => updateSearch(action, { query }),
    onPick: (device, { source, source_id }) =>
      updateSearch(action, { picked: { device, source: { source, source_id } }, sourceNotice: null }),
  })}
  <div class="actions settings-page-ha-actions"><button type="button" class="secondary settings-page-ha-secondary" @click=${cancel}>Cancel</button></div>`;
}

function edit(editor: Editor, sensor: SavedSensor) {
  const { id, discovery, retry, cancel } = editor;
  const result = editDevice(sensor, discovery);
  return dialog(
    `${id}-edit`,
    "Edit sensor",
    "dialog",
    cancel,
    html`
    <p>Change the readings assigned to this device and destination.</p>
    <div class="ha-panel settings-page-ha-panel">
      ${
        result.kind === "ready"
          ? renderAssignment(editor, sensor.type, result.device, result.discovery, sensor)
          : unavailableEdit(sensor, result, retry, cancel)
      }
    </div>
  `,
  );
}

function renderAssignment(
  editor: Editor,
  type: SensorType,
  device: Device,
  source: Source,
  edit?: SavedSensor,
  back?: () => void,
) {
  const { id, stores, draft, error, busy, change, cancel, write } = editor;
  return assignment({
    id,
    device,
    source,
    store: stores[type],
    draft,
    error,
    busy,
    ...(edit ? { edit } : {}),
    ...(back ? { back } : {}),
    change,
    cancel,
    save: (link) => write(type, { kind: "save", link }),
  });
}

function addInstructions(picked: boolean, printers: boolean) {
  if (picked) return "Choose the readings to use and where they belong.";
  return printers
    ? "Choose a sensor type, then search compatible devices by name or area."
    : "Select a Home Assistant device to see its measurements. Climate and dryer meter readings can come from different devices.";
}
