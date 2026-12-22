import { useRef, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { useFilamentCapabilities } from "../../filament/host";
import { Banner } from "../../ui";
import { AddSensor } from "./add-sensor";
import { EditSensor } from "./edit-sensor";
import { type SavedSensor, SavedSensors, type SensorAction } from "./saved-sensors";
import { sensorOptions } from "./sensors";
import { type BindingStore, useBindings } from "./use-bindings";

type Action = { kind: "add" } | { kind: SensorAction; sensor: SavedSensor };
type ConnectionControls = { canAdd: boolean; testing: boolean };
type BindingStores = Record<SavedSensor["type"], BindingStore>;

export function SensorBindings({ connection }: { connection: ConnectionControls | null }) {
  const configured = connection !== null;
  const stores = { power: useBindings("power", configured), climate: useBindings("climate", configured) };
  const [action, setAction] = useState<Action | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const addButton = useRef<HTMLButtonElement>(null);
  const sensorsHeading = useRef<HTMLHeadingElement>(null);

  function open(next: Action) {
    setNotice(null);
    setError(null);
    setAction(next);
  }

  function saved(message: string) {
    setAction(null);
    setNotice(message);
  }

  function conflict(message: string) {
    setAction(null);
    setError(message);
  }

  const feedback = (
    <>
      {notice ? <p role="status">{notice}</p> : null}
      {error ? <Banner>{error}</Banner> : null}
    </>
  );
  // Filament keeps old climate links even after the Home Assistant connection is removed.
  if (!configured && !stores.climate.hasBindings) return feedback;

  return (
    <section className="ha-sensors" aria-label="Sensors">
      <div className="ha-row">
        <h3 ref={sensorsHeading} tabIndex={-1}>
          Sensors
        </h3>
        {connection?.canAdd ? (
          <button ref={addButton} type="button" disabled={connection.testing} onClick={() => open({ kind: "add" })}>
            Add sensor
          </button>
        ) : null}
      </div>
      {feedback}
      <SensorRows connection={connection} stores={stores} onAction={(kind, sensor) => open({ kind, sensor })} />
      {action?.kind === "add" ? (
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
          onConflict={conflict}
        />
      ) : null}
      {action?.kind === "remove" ? (
        <RemoveSensor
          sensor={action.sensor}
          store={stores[action.sensor.type]}
          onCancel={() => setAction(null)}
          onRemoved={() => saved("Sensor removed.")}
          onConflict={conflict}
        />
      ) : null}
    </section>
  );
}

function SensorRows({
  connection,
  stores,
  onAction,
}: {
  connection: ConnectionControls | null;
  stores: BindingStores;
  onAction: (kind: SensorAction, sensor: SavedSensor) => void;
}) {
  const types = sensorOptions(useFilamentCapabilities().printers && !!connection);
  const edit = connection && (connection.testing ? "disabled" : "enabled");
  return types.map((type) => (
    <SavedSensors key={type} type={type} store={stores[type]} edit={edit} onAction={onAction} />
  ));
}

function RemoveSensor({
  sensor,
  store,
  onCancel,
  onRemoved,
  onConflict,
}: {
  sensor: SavedSensor;
  store: BindingStore;
  onCancel: () => void;
  onRemoved: () => void;
  onConflict: (message: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function confirm() {
    if (busy) return;
    setBusy(true);
    setError(null);
    const result = await store.remove(sensor.binding);
    setBusy(false);
    if (result.ok) onRemoved();
    else if (result.status === 409) onConflict(result.error);
    else setError(result.error);
  }

  return (
    <ConfirmDialog
      title="Remove sensor?"
      confirm="Remove sensor"
      busyConfirm="Removing…"
      notice={error}
      busy={busy}
      onConfirm={() => void confirm()}
      onCancel={() => {
        if (!busy) onCancel();
      }}
    >
      Unlink {sensor.binding.deviceName} from {sensor.destination}? The device in Home Assistant is not changed.
    </ConfirmDialog>
  );
}
