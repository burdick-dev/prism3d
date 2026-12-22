import { Banner, Button } from "../../ui";
import type { Binding } from "./binding-api";
import { roleLabel, type SensorType, sensorTypes } from "./sensors";
import type { BindingStore } from "./use-bindings";

export type SavedSensor = { type: SensorType; binding: Binding; destination: string };
export type SensorAction = "edit" | "remove";
type Actions = {
  edit: "enabled" | "disabled" | null;
  onAction: (action: SensorAction, sensor: SavedSensor) => void;
};

export function SavedSensors({ type, store, edit, onAction }: Actions & { type: SensorType; store: BindingStore }) {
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
        return (
          <SavedSensorRow
            key={JSON.stringify([binding.target, binding.deviceId])}
            sensor={{ type, binding, destination }}
            edit={edit}
            onAction={onAction}
          />
        );
      })}
    </ul>
  );
}

function SavedSensorRow({ sensor, edit, onAction }: Actions & { sensor: SavedSensor }) {
  const { type, binding, destination } = sensor;
  const roles = sensorTypes[type].roles.filter((role) => binding.entities[role]).map((role) => roleLabel[role]);
  return (
    <li className="ha-row ha-saved-sensor">
      <div>
        <p>{binding.deviceName}</p>
        <p className="hint">{[destination, roles.join(", ")].filter(Boolean).join(" · ")}</p>
      </div>
      <div className="ha-sensor-actions">
        {edit ? (
          <Button
            type="button"
            variant="secondary"
            aria-label={`Edit ${binding.deviceName} for ${destination}`}
            onClick={() => onAction("edit", sensor)}
            disabled={edit === "disabled"}
          >
            Edit
          </Button>
        ) : null}
        <Button
          type="button"
          variant="secondary"
          aria-label={`Remove ${binding.deviceName} from ${destination}`}
          onClick={() => onAction("remove", sensor)}
        >
          Remove
        </Button>
      </div>
    </li>
  );
}
