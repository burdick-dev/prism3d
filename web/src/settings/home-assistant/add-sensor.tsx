import { useEffect, useId, useRef, useState } from "react";
import { Banner, Button } from "../../ui";
import { readDevices } from "./api";
import { DeviceSearch } from "./device-search";
import { LinkSensor } from "./link-sensor";
import { type Device, type DiscoverySource, type SensorType, sensorTypes } from "./sensors";
import type { BindingStore } from "./use-bindings";
import { useResource } from "./use-resource";
import "../../confirm-dialog.css";
import "./add-sensor.css";

export function AddSensor({
  stores,
  onCancel,
  onSaved,
}: {
  stores: Record<SensorType, BindingStore>;
  onCancel: () => void;
  onSaved: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const step = useRef<HTMLHeadingElement>(null);
  const title = useId();
  const [type, setType] = useState<SensorType>("power");
  const [query, setQuery] = useState("");
  const [picked, setPicked] = useState<{ device: Device; source: DiscoverySource } | null>(null);
  const [saving, setSaving] = useState(false);
  const [sourceNotice, setSourceNotice] = useState<string | null>(null);
  const resource = useResource(readDevices);
  const discovery = resource.result?.ok ? resource.result.data : null;

  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    const node = dialog.current;
    if (node && !node.open) node.showModal();
    return () => {
      if (node?.open) node.close();
      opener?.focus();
    };
  }, []);

  useEffect(() => {
    step.current?.focus();
  }, [picked]);

  const save: BindingStore["add"] = async (link) => {
    setSaving(true);
    const result = await stores[type].add(link);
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
    <dialog
      ref={dialog}
      aria-labelledby={title}
      className="dialog ha-device-dialog"
      onCancel={(event) => {
        event.preventDefault();
        if (!saving) onCancel();
      }}
    >
      <div className="dialog-body">
        <h2 id={title} ref={step} tabIndex={-1}>
          {picked ? "Choose compatible entities" : "Find a Home Assistant device"}
        </h2>
        <p>
          {picked
            ? "Choose the readings to use and where they belong."
            : "Choose a sensor type, then search compatible devices by name or area."}
        </p>
        <div className="ha-panel">
          <h3>Add sensor</h3>
          {sourceNotice ? <Banner>{sourceNotice}</Banner> : null}
          {discovery?.source ? (
            <p className="hint">
              Home Assistant: <span>{discovery.source}</span>
            </p>
          ) : null}
          <fieldset className="chips" aria-label="Sensor type" disabled={saving}>
            {(["power", "climate"] as const).map((id) => (
              <Button
                key={id}
                type="button"
                className={`chip${type === id ? " current" : ""}`}
                aria-pressed={type === id}
                onClick={() => {
                  if (type !== id) {
                    setType(id);
                    setPicked(null);
                  }
                }}
              >
                {sensorTypes[id].label}
              </Button>
            ))}
          </fieldset>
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
      </div>
    </dialog>
  );
}
