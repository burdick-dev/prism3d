import { useState } from "react";
import { useFilamentCapabilities, useHomeAssistantApp } from "../../filament/host";
import { Banner, Button } from "../../ui";
import { readDevices } from "./api";
import { DeviceSearch } from "./device-search";
import { LinkSensor } from "./link-sensor";
import { SensorDialog } from "./sensor-dialog";
import { type Device, type DiscoverySource, type SensorType, sensorOptions, sensorTypes } from "./sensors";
import type { BindingStore } from "./use-bindings";
import { useResource } from "./use-resource";

export function AddSensor({
  stores,
  onCancel,
  onSaved,
}: {
  stores: Record<SensorType, BindingStore>;
  onCancel: () => void;
  onSaved: () => void;
}) {
  const { printers } = useFilamentCapabilities();
  const app = useHomeAssistantApp();
  const types = sensorOptions(printers);
  const [type, setType] = useState<SensorType>(types[0]);
  const [query, setQuery] = useState("");
  const [picked, setPicked] = useState<{ device: Device; source: DiscoverySource } | null>(null);
  const [saving, setSaving] = useState(false);
  const [sourceNotice, setSourceNotice] = useState<string | null>(null);
  const resource = useResource(readDevices);
  const discovery = resource.result?.ok ? resource.result.data : null;

  const save: BindingStore["save"] = async (link) => {
    setSaving(true);
    const result = await stores[type].save(link);
    setSaving(false);
    if (result.ok) {
      onSaved();
    } else if (result.status === 409 && result.code === "home_assistant_source_changed") {
      setSourceNotice(result.error);
      setPicked(null);
      setQuery("");
      resource.retry();
    }
    return result;
  };

  return (
    <SensorDialog
      heading={picked ? "Choose compatible entities" : "Find a Home Assistant device"}
      busy={saving}
      onCancel={onCancel}
    >
      <p>{instructions(!!picked, printers)}</p>
      <div className="ha-panel">
        <h3>Add sensor</h3>
        {sourceNotice ? <Banner>{sourceNotice}</Banner> : null}
        {!app && discovery?.source ? (
          <p className="hint">
            Home Assistant: <span>{discovery.source}</span>
          </p>
        ) : null}
        {types.length > 1 && (
          <SensorTypes
            types={types}
            type={type}
            busy={saving}
            onChoose={(id) => {
              if (type === id) return;
              setType(id);
              setPicked(null);
            }}
          />
        )}
        {picked ? (
          <LinkSensor
            device={picked.device}
            type={type}
            source={picked.source}
            store={stores[type]}
            busy={saving}
            onBack={() => setPicked(null)}
            onCancel={onCancel}
            onSave={save}
          />
        ) : (
          <>
            <DeviceSearch
              resource={resource}
              query={query}
              type={type}
              onQuery={setQuery}
              onPick={(device) => {
                if (!discovery) return;
                setSourceNotice(null);
                setPicked({ device, source: { source: discovery.source, source_id: discovery.source_id } });
              }}
            />
            <div className="actions">
              <Button type="button" variant="secondary" onClick={onCancel}>
                Cancel
              </Button>
            </div>
          </>
        )}
      </div>
      {!picked ? (
        <p className="hint">
          Each result groups readings from one device. Only compatible entities appear in the next step.
        </p>
      ) : null}
    </SensorDialog>
  );
}

function instructions(picked: boolean, printers: boolean) {
  if (picked) return "Choose the readings to use and where they belong.";
  return printers
    ? "Choose a sensor type, then search compatible devices by name or area."
    : "Select a Home Assistant device to see its measurements. Climate and dryer meter readings can come from different devices.";
}

function SensorTypes({
  types,
  type,
  busy,
  onChoose,
}: {
  types: readonly SensorType[];
  type: SensorType;
  busy: boolean;
  onChoose: (type: SensorType) => void;
}) {
  return (
    <fieldset className="chips" aria-label="Sensor type" disabled={busy}>
      {types.map((id) => (
        <Button
          key={id}
          type="button"
          className={`chip${type === id ? " current" : ""}`}
          aria-pressed={type === id}
          onClick={() => onChoose(id)}
        >
          {sensorTypes[id].label}
        </Button>
      ))}
    </fieldset>
  );
}
