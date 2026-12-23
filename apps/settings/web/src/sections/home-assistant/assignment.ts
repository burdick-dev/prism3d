import { html, nothing } from "lit";
import type { Link } from "./binding-api";
import { type SavedSensor, type SensorStore, targetOptions } from "./sensor-store";
import { type Choices, type Device, type Role, reading, rolesFor, type Source, sensorTypes } from "./sensors";
import { banner, failureOf, inputValue } from "./view";

export type Assignment = { choices: Choices; target: string };

type AssignmentForm = {
  id: string;
  device: Device;
  source: Source;
  store: SensorStore;
  edit?: SavedSensor;
  draft: Assignment;
  error: string | null;
  busy: boolean;
  change: (value: Partial<Assignment>) => void;
  back?: () => void;
  cancel: () => void;
  save: (link: Link) => void;
};

export function assignment(form: AssignmentForm) {
  const { id, device, draft, edit, busy } = form;
  const { options, roles, warning, link } = proposedLink(form);
  return html`
    <form class="ha-link-form settings-page-ha-form" @submit=${(event: Event) => {
      event.preventDefault();
      if (link && !busy) form.save(link);
    }}>
      ${pickedDevice(device, roles, busy, form.back)}
      ${targetField(form, options)}
      ${roles.map((role) =>
        roleChoice(id, role, draft.choices[role.kind] ?? "", busy, (value) =>
          form.change({ choices: { [role.kind]: value } }),
        ),
      )}
      ${warning ? banner(warning) : nothing}
      <p class="hint settings-page-ha-hint">${edit ? "Choose at least one entity." : "Choose at least one entity and a destination."}</p>
      ${form.error ? banner(form.error) : nothing}
      ${assignmentActions(form, !!link)}
    </form>`;
}

function proposedLink({ store, device, source, draft, edit }: AssignmentForm) {
  const options = targetOptions(store, device, edit?.binding);
  const selected = options.find((option) => option.id === draft.target);
  const roles = rolesFor(device, store.type).filter(({ kind }) => (selected ? selected.roles.includes(kind) : !edit));
  const entries = roles.filter(({ kind }) => draft.choices[kind]).map(({ kind }) => [kind, draft.choices[kind]]);
  const warning = assignmentWarning(store.type === "climate", source, roles, draft.choices);
  if (!canAssign(selected?.linked, entries.length, warning, store)) return { options, roles, warning, link: null };
  const link: Link = {
    target: draft.target,
    ...source,
    deviceId: device.id,
    deviceName: edit?.binding.deviceName ?? device.name,
    entities: Object.fromEntries(entries),
    revision: edit?.binding.revision,
  };
  return { options, roles, warning, link };
}

function canAssign(linked: boolean | undefined, count: number, warning: string | null, store: SensorStore) {
  return linked === false && count > 0 && !warning && !store.failed;
}

function assignmentActions({ busy, cancel, edit }: AssignmentForm, ready: boolean) {
  return html`<div class="actions settings-page-ha-actions">
    <button type="button" class="secondary settings-page-ha-secondary" ?disabled=${busy} @click=${cancel}>Cancel</button>
    <button type="submit" class="settings-page-ha-primary" ?disabled=${!ready || busy}>${submitLabel(!!edit, busy)}</button>
  </div>`;
}

function assignmentWarning(climate: boolean, source: Source, roles: ReturnType<typeof rolesFor>, choices: Choices) {
  if (climate && !(source.source && source.source_id)) {
    return "Could not identify the Home Assistant connection. Reopen the sensor editor to try again.";
  }
  const unavailable = roles.some(({ kind, entities }) => {
    const choice = choices[kind];
    return choice && !entities.some(({ id }) => id === choice);
  });
  return unavailable ? "Replace or clear unavailable entities before saving." : null;
}

function submitLabel(editing: boolean, busy: boolean) {
  if (editing) return busy ? "Saving…" : "Save changes";
  return busy ? "Adding…" : "Add sensor";
}

function pickedDevice(device: Device, roles: ReturnType<typeof rolesFor>, busy: boolean, back?: () => void) {
  const count = roles.reduce((total, role) => total + role.entities.length, 0);
  return html`<div class="ha-picked-device settings-page-ha-picked">
    <div class="ha-row settings-page-ha-row">
      <span>${device.name}</span>
      ${
        back
          ? html`<button type="button" class="secondary settings-page-ha-secondary" ?disabled=${busy} @click=${back}>Change device</button>`
          : nothing
      }
    </div>
    <p class="hint settings-page-ha-hint">${[device.area, `${count} compatible ${count === 1 ? "entity" : "entities"}`].filter(Boolean).join(" · ")}</p>
  </div>`;
}

type RoleOptions = { kind: Role; label: string; entities: Device["entities"] };

function roleChoice(
  prefix: string,
  { kind, label, entities }: RoleOptions,
  id: string,
  busy: boolean,
  choose: (id: string) => void,
) {
  const hint = `${prefix}-${kind}-hint`;
  const selected = entities.find((entity) => entity.id === id);
  if (!entities.length && !id)
    return html`<p class="hint settings-page-ha-hint">No ${label.toLowerCase()} entities on this device.</p>`;
  const controlsPlug = kind === "plug_state" && entities.length > 0;
  return html`<div class="field settings-page-ha-field">
    <label class="settings-page-ha-label" for=${`${prefix}-${kind}`}>${label} · optional</label>
    <select class="settings-page-ha-input" id=${`${prefix}-${kind}`} aria-describedby=${controlsPlug ? hint : nothing}
      ?disabled=${busy} @change=${(event: Event) => choose(inputValue(event))}>
      <option value="" .selected=${!id}>None</option>
      ${selected ? nothing : unavailableOption(id)}
      ${entities.map((entity) => html`<option value=${entity.id} .selected=${entity.id === id}>${entity.name} · ${reading(entity)}</option>`)}
    </select>
    ${controlsPlug ? html`<p class="hint settings-page-ha-hint" id=${hint}>Assigning a plug switch enables manual on/off from the printer card.</p>` : nothing}
    ${selected ? html`<output class="ha-reading settings-page-ha-reading">${reading(selected)}</output>` : nothing}
  </div>`;
}

function unavailableOption(id: string) {
  return id ? html`<option value=${id} .selected=${true} disabled>Unavailable: ${id}</option>` : nothing;
}

function targetField(form: AssignmentForm, options: ReturnType<typeof targetOptions>) {
  const { store, draft, edit } = form;
  const noun = sensorTypes[store.type].destination;
  const error = failureOf(store.failed?.value);
  if (error) {
    return html`${banner(error.message)}
      <button type="button" class="secondary settings-page-ha-secondary" @click=${() => store.failed?.retry()}>Retry</button>`;
  }
  if (!store.current || !store.targets) return html`<p role="status">Loading destinations…</p>`;
  if (edit) return linkedTarget(noun, options.find((option) => option.id === draft.target)?.name);
  return targetPicker(form, noun, options);
}

function linkedTarget(noun: string, name?: string) {
  return name
    ? html`<dl class="ha-details settings-page-ha-details"><dt class="settings-page-ha-label">Linked ${noun}</dt><dd class="settings-page-ha-value">${name}</dd></dl>`
    : banner(`The linked ${noun} is no longer available.`);
}

function targetPicker(form: AssignmentForm, noun: "printer" | "place", options: ReturnType<typeof targetOptions>) {
  const { id, draft, busy, change } = form;
  if (!options.length) return html`<p>No eligible ${noun}s found.</p>`;
  return html`<div class="field settings-page-ha-field">
    <label class="settings-page-ha-label" for=${`${id}-destination`}>Link to ${noun}</label>
    <select class="settings-page-ha-input" id=${`${id}-destination`} ?disabled=${busy}
      @change=${(event: Event) => change({ target: inputValue(event) })}>
      <option value="" .selected=${!draft.target}>Choose a ${noun}</option>
      ${options.map((item) => html`<option value=${item.id} .selected=${item.id === draft.target} ?disabled=${item.linked}>${item.name}${item.linked ? " (already linked)" : ""}</option>`)}
    </select>
    ${
      options.some((item) => item.linked)
        ? html`<p class="hint settings-page-ha-hint">${
            noun === "printer"
              ? "Remove the existing sensor before linking a new one to the same printer."
              : "Edit an existing link to change its readings. A place can use each reading only once."
          }</p>`
        : nothing
    }
  </div>`;
}
