import { useState } from "react";
import { Banner, Button } from "../../ui";
import { readDevices } from "./api";
import { LinkSensor } from "./link-sensor";
import type { SavedSensor } from "./saved-sensors";
import { SensorDialog } from "./sensor-dialog";
import { type Discovery, rolesFor } from "./sensors";
import type { BindingStore } from "./use-bindings";
import { type Resource, useResource } from "./use-resource";

type EditProps = {
  sensor: SavedSensor;
  store: BindingStore;
  onCancel: () => void;
  onSaved: () => void;
  onConflict: (error: string) => void;
  fallbackFocus: () => HTMLElement | null;
};

export function EditSensor({ sensor, store, onCancel, onSaved, onConflict, fallbackFocus }: EditProps) {
  const resource = useResource(readDevices);
  const [saving, setSaving] = useState(false);
  const save: BindingStore["save"] = async (link) => {
    setSaving(true);
    const result = await store.save(link);
    setSaving(false);
    if (result.ok) onSaved();
    else if (result.status === 409) onConflict(result.error);
    return result;
  };

  return (
    <SensorDialog heading="Edit sensor" busy={saving} onCancel={onCancel} fallbackFocus={fallbackFocus}>
      <p>Change the readings assigned to this device and destination.</p>
      <div className="ha-panel">
        <EditAssignment
          sensor={sensor}
          store={store}
          resource={resource}
          busy={saving}
          onSave={save}
          onCancel={onCancel}
        />
      </div>
    </SensorDialog>
  );
}

function EditAssignment({
  sensor,
  store,
  resource,
  busy,
  onSave,
  onCancel,
}: {
  sensor: SavedSensor;
  store: BindingStore;
  resource: Resource<Discovery>;
  busy: boolean;
  onSave: BindingStore["save"];
  onCancel: () => void;
}) {
  const { binding, type, destination } = sensor;
  const { result, retry } = resource;
  const discovery = result?.ok ? result.data : null;
  const device = discovery?.devices.find(({ id }) => id === binding.deviceId);
  const saved = binding.source;
  const differentSource =
    saved && discovery && (saved.source !== discovery.source || saved.source_id !== discovery.source_id);
  if (discovery && device && !differentSource && rolesFor(device, type).some(({ entities }) => entities.length)) {
    return (
      <LinkSensor
        device={device}
        type={type}
        source={{ source: discovery.source, source_id: discovery.source_id }}
        store={store}
        edit={sensor}
        busy={busy}
        onSave={onSave}
        onCancel={onCancel}
      />
    );
  }

  const unavailable = differentSource
    ? "This sensor was linked to a different Home Assistant connection. Its saved binding is unchanged."
    : "The saved device is not available with compatible entities in Home Assistant. The sensor is still linked.";
  const code = differentSource ? "different_source" : "device_unavailable";
  return (
    <>
      <p>
        {binding.deviceName} · {destination}
      </p>
      {result ? (
        <Banner code={result.ok ? code : "devices_unread"}>{result.ok ? unavailable : result.error}</Banner>
      ) : (
        <p role="status">Loading devices…</p>
      )}
      <div className="actions">
        <Button type="button" variant="secondary" onClick={onCancel}>
          Cancel
        </Button>
        {result ? (
          <Button type="button" variant="secondary" onClick={retry}>
            Retry
          </Button>
        ) : null}
      </div>
    </>
  );
}
