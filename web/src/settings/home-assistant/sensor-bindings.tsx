import { useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Banner, Button } from "../../ui";
import { AddSensor } from "./add-sensor";
import type { Binding } from "./binding-api";
import { roleLabel, type SensorType, sensorTypes } from "./sensors";
import { type BindingStore, useBindings } from "./use-bindings";

type SavedSensor = { type: SensorType; binding: Binding; destination: string };

export function SensorBindings({ canAdd, testing }: { canAdd: boolean; testing: boolean }) {
  const stores = { power: useBindings("power"), climate: useBindings("climate") };
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<SavedSensor | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  function remove(sensor: SavedSensor) {
    setNotice(null);
    setError(null);
    setRemoving(sensor);
  }

  async function confirm(sensor: SavedSensor) {
    if (busy) return;
    setBusy(true);
    setError(null);
    const result = await stores[sensor.type].remove(sensor.binding);
    setBusy(false);
    if (!result.ok) {
      setError(result.error);
      if (result.status === 409) setRemoving(null);
      return;
    }
    setRemoving(null);
    setNotice("Sensor removed.");
  }

  return (
    <section className="ha-sensors" aria-label="Sensors">
      <div className="ha-row">
        <h3>Sensors</h3>
        {canAdd ? (
          <Button
            type="button"
            disabled={testing}
            onClick={() => {
              setNotice(null);
              setAdding(true);
            }}
          >
            Add sensor
          </Button>
        ) : null}
      </div>
      {notice ? <p role="status">{notice}</p> : null}
      {error && !removing ? <Banner>{error}</Banner> : null}
      <SavedSensors type="power" store={stores.power} onRemove={remove} />
      <SavedSensors type="climate" store={stores.climate} onRemove={remove} />
      {adding && canAdd ? (
        <AddSensor
          stores={stores}
          onCancel={() => setAdding(false)}
          onSaved={() => {
            setAdding(false);
            setNotice("Sensor added.");
          }}
        />
      ) : null}
      {removing ? (
        <ConfirmDialog
          title="Remove sensor?"
          confirm="Remove sensor"
          busyConfirm="Removing…"
          notice={error}
          busy={busy}
          onConfirm={() => void confirm(removing)}
          onCancel={() => {
            if (busy) return;
            setRemoving(null);
            setError(null);
          }}
        >
          Unlink {removing.binding.deviceName} from {removing.destination}? The device in Home Assistant is not changed.
        </ConfirmDialog>
      ) : null}
    </section>
  );
}

function SavedSensors({
  type,
  store,
  onRemove,
}: {
  type: SensorType;
  store: BindingStore;
  onRemove: (sensor: SavedSensor) => void;
}) {
  const { bindings, destinations } = store;
  if (!bindings.result) return <p className="hint">Loading {type} sensors…</p>;
  if (!bindings.result.ok) {
    return (
      <div className="ha-panel">
        <Banner>{bindings.result.error}</Banner>
        <Button type="button" variant="secondary" onClick={bindings.retry}>
          Retry {type} sensors
        </Button>
      </div>
    );
  }
  if (bindings.result.data.length === 0) return <p className="hint">No {type} sensors linked.</p>;
  const targets = destinations.result?.ok ? destinations.result.data : [];
  return (
    <ul className="ha-saved-sensors">
      {bindings.result.data.map((binding) => {
        const name = targets.find((target) => target.id === binding.target)?.name;
        const destination = name ?? `${type === "power" ? "Printer" : "Place"} ${binding.target}`;
        return <SavedSensorRow key={binding.target} sensor={{ type, binding, destination }} onRemove={onRemove} />;
      })}
    </ul>
  );
}

function SavedSensorRow({ sensor, onRemove }: { sensor: SavedSensor; onRemove: (sensor: SavedSensor) => void }) {
  const { type, binding, destination } = sensor;
  const roles = sensorTypes[type].roles.filter((role) => binding.entities[role]).map((role) => roleLabel[role]);
  return (
    <li className="ha-row ha-saved-sensor">
      <div>
        <p>{binding.deviceName}</p>
        <p className="hint">{[destination, roles.join(", ")].filter(Boolean).join(" · ")}</p>
      </div>
      <Button
        type="button"
        variant="secondary"
        aria-label={`Remove ${binding.deviceName} from ${destination}`}
        onClick={() => onRemove(sensor)}
      >
        Remove
      </Button>
    </li>
  );
}
