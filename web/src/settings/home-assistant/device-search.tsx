import { useId } from "react";
import { Banner, Button } from "../../ui";
import { type Device, type Discovery, rolesFor, type SensorType, searchDevices } from "./sensors";
import type { Resource } from "./use-resource";

export function DeviceSearch({
  resource,
  type,
  query,
  onQuery,
  onPick,
}: {
  resource: Resource<Discovery>;
  type: SensorType;
  query: string;
  onQuery: (value: string) => void;
  onPick: (device: Device) => void;
}) {
  const { result, retry } = resource;
  const searchId = useId();
  if (result === null) return <p role="status">Loading devices…</p>;
  if (!result.ok) {
    return (
      <>
        <Banner>{result.error}</Banner>
        <Button type="button" variant="secondary" onClick={retry}>
          Retry
        </Button>
      </>
    );
  }
  const devices = searchDevices(result.data.devices, type, query);
  return (
    <>
      <div className="field">
        <label htmlFor={searchId}>Search devices</label>
        <input id={searchId} type="search" value={query} onChange={(event) => onQuery(event.target.value)} />
      </div>
      {devices.length > 0 ? (
        <ul className="ha-device-results">
          {devices.map((device) => (
            <DeviceResult key={device.id} device={device} type={type} onPick={() => onPick(device)} />
          ))}
        </ul>
      ) : null}
      <p className="hint" role="status">
        {deviceCount(devices.length, query)}
      </p>
    </>
  );
}

function DeviceResult({ device, type, onPick }: { device: Device; type: SensorType; onPick: () => void }) {
  const roles = rolesFor(device, type)
    .filter((role) => role.entities.length > 0)
    .map((role) => role.label)
    .join(", ");
  return (
    <li>
      <button type="button" onClick={onPick}>
        <span>{device.name}</span>
        <small className="hint">{[device.area, roles].filter(Boolean).join(" · ")}</small>
      </button>
    </li>
  );
}

function deviceCount(count: number, query: string) {
  if (count === 0) return query.trim() ? "No matching devices." : "No compatible devices.";
  return `${count} compatible ${count === 1 ? "device" : "devices"}`;
}
