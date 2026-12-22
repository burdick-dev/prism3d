import { useState } from "react";
import { Banner, Button, Select } from "../../ui";
import type { EntityChoices as Choices } from "./binding-api";
import { EntityChoices } from "./entity-choices";
import type { SavedSensor } from "./saved-sensors";
import { type Device, type DiscoverySource, rolesFor, type SensorType } from "./sensors";
import { targetOptions } from "./targets";
import type { BindingStore } from "./use-bindings";

export function LinkSensor({
  device,
  type,
  source,
  store,
  edit,
  busy,
  onBack,
  onCancel,
  onSave,
}: {
  device: Device;
  type: SensorType;
  source: DiscoverySource;
  store: BindingStore;
  edit?: SavedSensor;
  busy: boolean;
  onBack?: () => void;
  onCancel: () => void;
  onSave: BindingStore["save"];
}) {
  const [choices, setChoices] = useState<Choices>(edit?.binding.entities ?? {});
  const [newTarget, setTarget] = useState("");
  const [error, setError] = useState<string | null>(null);
  const target = edit?.binding.target ?? newTarget;
  const options = targetOptions(store, type, device, edit?.binding);
  const selected = options.find((option) => option.id === target);
  const roles = rolesFor(device, type).filter(({ kind }) => (selected ? selected.roles.includes(kind) : !edit));
  const entries = roles.filter(({ kind }) => choices[kind]).map(({ kind }) => [kind, choices[kind]]);
  const warning = assignmentWarning(type, source, roles, choices);
  const ready = selected && !selected.linked && entries.length > 0 && !warning;

  async function save() {
    if (busy || !ready) return;
    setError(null);
    const result = await onSave({
      target,
      ...source,
      deviceId: device.id,
      deviceName: edit?.binding.deviceName ?? device.name,
      entities: Object.fromEntries(entries),
      revision: edit?.binding.revision,
    });
    if (!result.ok) setError(result.error);
  }

  return (
    <form
      className="ha-link-form"
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <EntityChoices
        device={device}
        roles={roles}
        choices={choices}
        busy={busy}
        onBack={onBack}
        onChoose={(role, id) => {
          setChoices({ ...choices, [role]: id });
          setError(null);
        }}
      >
        <TargetField
          type={type}
          store={store}
          options={options}
          target={target}
          editing={!!edit}
          busy={busy}
          onChange={(id) => {
            setTarget(id);
            setError(null);
          }}
        />
      </EntityChoices>
      {warning ? <Banner>{warning}</Banner> : null}
      <p className="hint">{edit ? "Choose at least one entity." : "Choose at least one entity and a destination."}</p>
      {error ? <Banner>{error}</Banner> : null}
      <div className="actions">
        <Button type="button" variant="secondary" disabled={busy} onClick={onCancel}>
          Cancel
        </Button>
        <Button type="submit" disabled={!ready || busy}>
          {submitLabel(!!edit, busy)}
        </Button>
      </div>
    </form>
  );
}

function assignmentWarning(
  type: SensorType,
  source: DiscoverySource,
  roles: ReturnType<typeof rolesFor>,
  choices: Choices,
) {
  if (type === "climate" && !(source.source && source.source_id)) {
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

function TargetField({
  type,
  store,
  options,
  target,
  editing,
  busy,
  onChange,
}: {
  type: SensorType;
  store: BindingStore;
  options: ReturnType<typeof targetOptions>;
  target: string;
  editing: boolean;
  busy: boolean;
  onChange: (target: string) => void;
}) {
  const { bindings, destinations } = store;
  const noun = type === "power" ? "printer" : "place";
  const failed = [bindings, destinations].find((resource) => resource.result?.ok === false);
  if (failed?.result?.ok === false) {
    return (
      <>
        <Banner>{failed.result.error}</Banner>
        <Button type="button" variant="secondary" onClick={failed.retry}>
          Retry
        </Button>
      </>
    );
  }
  if (!bindings.result || !destinations.result) return <p role="status">Loading destinations…</p>;
  if (editing) {
    const selected = options.find((option) => option.id === target);
    if (!selected) return <Banner>The linked {noun} is no longer available.</Banner>;
    return (
      <dl className="ha-details">
        <dt>Linked {noun}</dt>
        <dd>{selected.name}</dd>
      </dl>
    );
  }
  return <TargetPicker noun={noun} options={options} target={target} busy={busy} onChange={onChange} />;
}

function TargetPicker({
  noun,
  options,
  target,
  busy,
  onChange,
}: {
  noun: "printer" | "place";
  options: ReturnType<typeof targetOptions>;
  target: string;
  busy: boolean;
  onChange: (target: string) => void;
}) {
  if (options.length === 0) return <p>No eligible {noun}s found.</p>;
  return (
    <div className="field">
      <Select
        label={`Link to ${noun}`}
        value={target}
        disabled={busy}
        onChange={(event) => onChange(event.target.value)}
      >
        <option value="">Choose a {noun}</option>
        {options.map((item) => (
          <option key={item.id} value={item.id} disabled={item.linked}>
            {item.name}
            {item.linked ? " (already linked)" : ""}
          </option>
        ))}
      </Select>
      {options.some((item) => item.linked) ? (
        <p className="hint">
          {noun === "printer"
            ? "Remove the existing sensor before linking a new one to the same printer."
            : "Edit an existing link to change its readings. A place can use each reading only once."}
        </p>
      ) : null}
    </div>
  );
}
