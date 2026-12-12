import { useState } from "react";
import { Banner, Button, Select } from "../../ui";
import type { EntityChoices as Choices } from "./binding-api";
import { EntityChoices } from "./entity-choices";
import type { Device, DiscoverySource, SensorType } from "./sensors";
import type { BindingStore } from "./use-bindings";

export function LinkSensor({
  device,
  type,
  source,
  store,
  busy,
  onBack,
  onCancel,
  onSave,
}: {
  device: Device;
  type: SensorType;
  source: DiscoverySource;
  store: BindingStore;
  busy: boolean;
  onBack: () => void;
  onCancel: () => void;
  onSave: BindingStore["add"];
}) {
  const [choices, setChoices] = useState<Choices>({});
  const [target, setTarget] = useState("");
  const [error, setError] = useState<string | null>(null);
  const options = targetOptions(store);
  const allowed = options.some((option) => option.id === target && !option.linked);
  const entries = Object.entries(choices).filter(([, id]) => id);
  const missingSource = type === "climate" && !(source.source && source.source_id);
  const ready = allowed && entries.length > 0 && !missingSource;

  async function save() {
    if (busy || !ready) return;
    setError(null);
    const result = await onSave({
      target,
      ...source,
      deviceId: device.id,
      deviceName: device.name,
      entities: Object.fromEntries(entries),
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
        type={type}
        choices={choices}
        busy={busy}
        onBack={onBack}
        onChoose={(role, id) => {
          setChoices({ ...choices, [role]: id });
          setError(null);
        }}
      />
      <TargetField
        type={type}
        store={store}
        options={options}
        target={target}
        busy={busy}
        onChange={(id) => {
          setTarget(id);
          setError(null);
        }}
      />
      {missingSource ? (
        <Banner>Could not identify the Home Assistant connection. Reopen Add sensor to try again.</Banner>
      ) : null}
      <p className="hint">Choose at least one entity and a destination.</p>
      {error ? <Banner>{error}</Banner> : null}
      <div className="actions">
        <Button type="button" variant="secondary" disabled={busy} onClick={onCancel}>
          Cancel
        </Button>
        <Button type="submit" disabled={!ready || busy}>
          {busy ? "Adding…" : "Add sensor"}
        </Button>
      </div>
    </form>
  );
}

function targetOptions({ bindings, destinations }: BindingStore) {
  if (!bindings.result?.ok || !destinations.result?.ok) return [];
  const occupied = new Set(bindings.result.data.map((binding) => binding.target));
  return destinations.result.data.map((item) => ({ ...item, linked: occupied.has(item.id) }));
}

function TargetField({
  type,
  store,
  options,
  target,
  busy,
  onChange,
}: {
  type: SensorType;
  store: BindingStore;
  options: ReturnType<typeof targetOptions>;
  target: string;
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
        <p className="hint">Remove the existing sensor before linking a new one to the same {noun}.</p>
      ) : null}
    </div>
  );
}
