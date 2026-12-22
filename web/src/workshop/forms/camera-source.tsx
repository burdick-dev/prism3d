import { Select } from "../../ui";
import { useUsbCameras } from "../data/use-usb-cameras";
import { CameraTest } from "./camera-test";
import "./camera-source.css";

type OptionProps = {
  value: string;
  label: string;
  hint?: string | undefined;
  checked: boolean;
  disabled?: boolean;
  onChange: () => void;
};

export function CameraOption({ label, hint, ...props }: OptionProps) {
  return (
    <div>
      <label>
        <input type="radio" name="camera_source" {...props} />
        {label}
      </label>
      {hint && <p className="hint">{hint}</p>}
    </div>
  );
}

type SourceProps = { source: string; initial: string; choose: (source: string) => void };

export function UsbCameraOption({ source, initial, choose }: SourceProps) {
  const selected = source.startsWith("usb:");
  const saved = initial.startsWith("usb:") ? initial.slice(4) : "";
  return (
    <>
      <CameraOption
        label="USB camera"
        hint="Connect a camera to the Prism3D host, not the device running this browser."
        value="usb"
        checked={selected}
        onChange={() => choose(`usb:${saved}`)}
      />
      {selected && <UsbDevices id={source.slice(4)} saved={saved} choose={choose} />}
    </>
  );
}

/** A missing saved device is still a valid choice. A missing draft must not select its neighbour. */
function selection(data: { id: string }[] | undefined, id: string, saved: string) {
  const listed = (value: string) => data?.some((device) => device.id === value);
  const missing = !!saved && !listed(saved);
  const available = listed(id);
  const selected = id === saved || available ? id : "";
  return { selected, available, missing, invalid: !!id && !selected };
}

function UsbDevices({ id, saved, choose }: { id: string; saved: string; choose: SourceProps["choose"] }) {
  const { data, isFetching, isError, refetch } = useUsbCameras();
  const { selected, available, missing, invalid } = selection(data, id, saved);
  return (
    <div className="camera-custom" aria-live="polite">
      <Select
        label="USB device"
        name="usb_id"
        required
        value={selected}
        onChange={(event) => choose(`usb:${event.target.value}`)}
      >
        <option value="" disabled>
          Choose a camera
        </option>
        {missing && <option value={saved}>Saved USB camera</option>}
        {data?.map(({ id, name }) => (
          <option key={id} value={id}>
            {name}
          </option>
        ))}
      </Select>
      <button type="button" className="link" disabled={isFetching} onClick={() => void refetch()}>
        Refresh
      </button>
      {isFetching && <p className="hint">Looking for USB cameras…</p>}
      {isError && <p className="hint">Could not load USB cameras. The list may be out of date. Try Refresh.</p>}
      {data && <DeviceNotice empty={!data.length} missing={missing && id === saved} invalid={invalid} />}
      {available && <CameraTest key={id} target={{ source: "usb", usb_id: id }} />}
    </div>
  );
}

function DeviceNotice({ empty, missing, invalid }: { empty: boolean; missing: boolean; invalid: boolean }) {
  if (missing) {
    return (
      <p className="hint">
        The saved USB camera is unavailable. Prism3D will keep it unless you choose another source.
      </p>
    );
  }
  if (invalid) return <p className="hint">The selected USB camera is unavailable. Reconnect it or choose another.</p>;
  if (!empty) return null;
  return (
    <p className="hint">
      No USB cameras found. Check the camera on the host. For Docker, map it into the container and recreate the printer
      service before refreshing.
    </p>
  );
}
