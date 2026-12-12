import { useRef, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Banner } from "../../ui";
import { AddSensor } from "./add-sensor";
import { EditSensor } from "./edit-sensor";
import { type SavedSensor, SavedSensors, type SensorAction } from "./saved-sensors";
import { useBindings } from "./use-bindings";

type Action = { kind: "add" } | { kind: SensorAction; sensor: SavedSensor };

export function SensorBindings({ canAdd, testing }: { canAdd: boolean; testing: boolean }) {
  const stores = { power: useBindings("power"), climate: useBindings("climate") };
  const [action, setAction] = useState<Action | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const addButton = useRef<HTMLButtonElement>(null);
  const sensorsHeading = useRef<HTMLHeadingElement>(null);
  const removing = action?.kind === "remove" ? action.sensor : null;

  function open(next: Action) {
    setNotice(null);
    setError(null);
    setAction(next);
  }

  function saved(message: string) {
    setAction(null);
    setNotice(message);
  }

  async function confirm(sensor: SavedSensor) {
    if (busy) return;
    setBusy(true);
    setError(null);
    const result = await stores[sensor.type].remove(sensor.binding);
    setBusy(false);
    if (!result.ok) {
      setError(result.error);
      if (result.status === 409) setAction(null);
      return;
    }
    saved("Sensor removed.");
  }

  return (
    <section className="ha-sensors" aria-label="Sensors">
      <div className="ha-row">
        <h3 ref={sensorsHeading} tabIndex={-1}>
          Sensors
        </h3>
        {canAdd ? (
          <button ref={addButton} type="button" disabled={testing} onClick={() => open({ kind: "add" })}>
            Add sensor
          </button>
        ) : null}
      </div>
      {notice ? <p role="status">{notice}</p> : null}
      {error && !removing ? <Banner>{error}</Banner> : null}
      {(["power", "climate"] as const).map((type) => (
        <SavedSensors
          key={type}
          type={type}
          store={stores[type]}
          testing={testing}
          onAction={(kind, sensor) => open({ kind, sensor })}
        />
      ))}
      {action?.kind === "add" && canAdd ? (
        <AddSensor stores={stores} onCancel={() => setAction(null)} onSaved={() => saved("Sensor added.")} />
      ) : null}
      {action?.kind === "edit" ? (
        <EditSensor
          sensor={action.sensor}
          store={stores[action.sensor.type]}
          fallbackFocus={() => {
            const add = addButton.current;
            return add?.isConnected && !add.disabled ? add : sensorsHeading.current;
          }}
          onCancel={() => setAction(null)}
          onSaved={() => saved("Sensor updated.")}
          onConflict={(message) => {
            setAction(null);
            setError(message);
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
            setAction(null);
            setError(null);
          }}
        >
          Unlink {removing.binding.deviceName} from {removing.destination}? The device in Home Assistant is not changed.
        </ConfirmDialog>
      ) : null}
    </section>
  );
}
