import { useState } from "react";
import { Banner, Button } from "../../ui";
import type { useWrite } from "../people/state";
import { addDevice, type Screen } from "./requests";
import { type Device, deviceLine, noDevices, pickIntro } from "./tailnet";

/** The tailnet's devices to add to the allowlist by name (ADR 0025), each once. */
export function TailnetPicker({
  devices,
  busy,
  write,
  screen,
  onAdded,
  onDone,
}: {
  devices: Device[];
  busy: boolean;
  write: ReturnType<typeof useWrite>["write"];
  screen: Screen;
  /** Reads the devices again, so one just added shows as listed. */
  onAdded: () => Promise<void>;
  onDone: () => void;
}) {
  const [problem, setProblem] = useState<string | null>(null);

  async function pick(device: Device) {
    setProblem(null);
    const refused = await write(() => addDevice(device.id, screen));
    if (refused) setProblem(refused);
    else if (refused === null) await onAdded();
  }

  return (
    <div className="tailnet-picker">
      <p>{pickIntro}</p>
      {devices.length ? (
        <div className="providers">
          {devices.map((device) => (
            <article key={device.id} className="provider">
              <div>
                <p className="provider-name">{device.name}</p>
                <p className="client-scopes">{device.addresses.join(", ")}</p>
                <p>{deviceLine(device)}</p>
              </div>
              <Button
                type="button"
                variant="secondary"
                disabled={busy || device.listed_as !== null}
                aria-label={device.listed_as ? `${device.name} is listed` : `Add ${device.name}`}
                onClick={() => void pick(device)}
              >
                {device.listed_as ? "Listed" : "Add"}
              </Button>
            </article>
          ))}
        </div>
      ) : (
        <p className="hint">{noDevices}</p>
      )}
      {problem ? <Banner>{problem}</Banner> : null}
      <div className="actions">
        <Button type="button" disabled={busy} onClick={onDone}>
          Done
        </Button>
      </div>
    </div>
  );
}
