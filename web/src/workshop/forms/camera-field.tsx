import { useState } from "react";
import { Field, Select } from "../../ui";
import type { CameraConfig } from "../data/camera";
import type { Camera, Printer } from "../data/printers";
import { CameraOption, UsbCameraOption } from "./camera-source";

/** These are shared printer settings, never a personal Prusa Connect camera. */
export function LocalCamera({ protocol, printer }: { protocol?: string; printer?: Printer }) {
  if (protocol !== "prusalink" && protocol !== "bambu") return null;
  return <LocalSources key={protocol} printer={printer} builtIn={protocol === "bambu"} />;
}

function LocalSources({ printer, builtIn }: { printer?: Printer; builtIn: boolean }) {
  const config = printer?.camera_config;
  const [initial] = useState(config?.usb_id ? `usb:${config.usb_id}` : "local");
  const [source, choose] = useState(initial);
  const local = source === "local";
  return (
    <fieldset className="camera-sources">
      <legend>Camera</legend>
      <input type="hidden" name="initial_camera_source" value={initial} />
      <CameraOption
        value="local"
        label={builtIn ? "Built-in camera or URL" : "Camera URL"}
        checked={local}
        onChange={() => choose("local")}
        hint={local && initial !== source ? "Saving will remove the USB camera from this printer." : undefined}
      />
      {local && <LocalAddress printer={printer} builtIn={builtIn} changed={source !== initial} />}
      <UsbCameraOption initial={initial} source={source} choose={choose} />
      {!local && <SnapshotField key={source} saved={config?.snapshot} changed={source !== initial} />}
      <CameraSharing />
    </fieldset>
  );
}

function LocalAddress({ printer, builtIn, changed }: { printer?: Printer; builtIn: boolean; changed: boolean }) {
  const config = printer?.camera_config;
  const custom = config?.custom ?? !builtIn;
  return (
    <div className="camera-custom">
      <CameraField saved={custom ? printer?.camera : null} config={config} builtIn={builtIn} changed={changed} />
      {!builtIn && (
        <p className="hint">
          For Buddy3D, use <code>rtsp://192.168.1.72/live</code> with the camera’s own IP, not the printer’s. Local RTSP
          is unencrypted. This feed is shared with the workshop.
        </p>
      )}
    </div>
  );
}

export function CameraSharing() {
  return (
    <p className="hint">
      Anyone in this workshop who can see this printer can see its camera. Images from USB cameras and URLs you enter
      may be shared as finish photos. Camera addresses aren’t shown to viewers.
    </p>
  );
}

type CameraProps = {
  saved?: Camera | null;
  config?: CameraConfig;
  builtIn?: boolean;
  required?: boolean;
  changed?: boolean;
  onEdit?: () => void;
};

function addressType(value: string) {
  if (!value.trim()) return null;
  return /^https?:\/\//i.test(value.trim()) ? "http" : "other";
}

/** Only the form holds a new address. Keep the saved format separate from the replacement's default. */
function useCameraFormat({ saved, config, onEdit }: CameraProps) {
  const [address, setAddress] = useState<ReturnType<typeof addressType>>(null);
  const [override, setOverride] = useState<string>();
  const [savedKind] = useState(config?.kind ?? "auto");
  const initial = address ? "auto" : savedKind;
  const kind = override ?? initial;
  const showFormat = (address ?? addressType(saved?.shown ?? "")) === "http";

  function enter(value: string) {
    const next = addressType(value);
    if (next !== address) setOverride(undefined);
    setAddress(next);
    onEdit?.();
  }

  function select(kind: string) {
    setOverride(kind);
    onEdit?.();
  }

  return { replacing: !!address, kind, initial, showFormat, enter, select };
}

/** The saved URL's path and query can be secret. Use the server's inference. */
function snapshotsOnly(
  { replacing, kind, initial }: ReturnType<typeof useCameraFormat>,
  { saved, config }: CameraProps,
) {
  if (replacing || kind !== "auto") return kind === "snapshot";
  return initial === "auto" ? saved?.kind === "snapshot" : config?.auto_snapshot === true;
}

export function CameraField(props: CameraProps) {
  const { saved, config, builtIn, required, changed, onEdit } = props;
  const [forget, setForget] = useState(false);
  const format = useCameraFormat(props);
  if (forget) {
    return (
      <p className="forget">
        <input type="hidden" name="forget_camera" value="1" />
        <input type="hidden" name="camera" value="" />
        The saved camera and its snapshot URL will be forgotten when you save. <Keep onClick={() => setForget(false)} />
      </p>
    );
  }
  return (
    <>
      <Field
        label={required ? "Camera URL" : "Camera URL (optional)"}
        required={required}
        name="camera"
        inputMode="url"
        spellCheck={false}
        autoComplete="off"
        placeholder={saved?.shown ?? "rtsp://camera.local/live"}
        hint={cameraHint(saved, builtIn)}
        onChange={(event) => format.enter(event.target.value)}
      />
      {saved && !format.replacing && <Forget label="camera" forget={() => setForget(true)} onEdit={onEdit} />}
      {format.showFormat && (
        <Select
          label="Camera format"
          name={format.kind !== format.initial ? "camera_kind" : undefined}
          value={format.kind}
          onChange={(event) => format.select(event.target.value)}
        >
          <option value="auto">Auto (from URL)</option>
          <option value="snapshot">JPEG snapshots</option>
          <option value="mjpeg">MJPEG stream</option>
        </Select>
      )}
      <SnapshotField
        saved={config?.snapshot}
        changed={changed || format.replacing}
        jpeg={snapshotsOnly(format, props)}
        onEdit={onEdit}
      />
    </>
  );
}

function cameraHint(saved?: Camera | null, builtIn?: boolean) {
  if (saved) return "A camera is saved. Leave this empty to keep it, or enter a new address.";
  const formats = "RTSP, MJPEG or a JPEG snapshot URL.";
  return builtIn ? `${formats} Leave empty to use the built-in camera.` : formats;
}

type SnapshotProps = { saved?: string; changed?: boolean; jpeg?: boolean; onEdit?: () => void };

export function SnapshotWarning() {
  return <p className="hint">Changing the camera clears the saved snapshot URL.</p>;
}

export function SnapshotField({ saved, changed, jpeg, onEdit }: SnapshotProps) {
  return (
    <>
      {saved && (jpeg || changed) && <SnapshotWarning />}
      {!jpeg && <SnapshotAddress saved={changed ? undefined : saved} onEdit={onEdit} />}
    </>
  );
}

function SnapshotAddress({ saved, onEdit }: Pick<SnapshotProps, "saved" | "onEdit">) {
  const [forget, setForget] = useState(false);
  const [entered, setEntered] = useState(false);
  if (saved && forget) {
    return (
      <p className="forget">
        <input type="hidden" name="forget_snapshot_url" value="1" />
        The snapshot URL will be forgotten when you save. <Keep onClick={() => setForget(false)} />
      </p>
    );
  }
  return (
    <>
      <Field
        label="Snapshot URL (optional)"
        name="snapshot_url"
        inputMode="url"
        autoComplete="off"
        spellCheck={false}
        placeholder={saved ?? "https://camera.local/snapshot.jpg"}
        hint={
          saved
            ? "Leave empty to keep the saved snapshot URL."
            : "HTTP or HTTPS JPEG for stills and finish photos. Without a stream, this becomes the camera feed."
        }
        onChange={(event) => {
          setEntered(!!event.target.value.trim());
          onEdit?.();
        }}
      />
      {saved && !entered && <Forget label="snapshot URL" forget={() => setForget(true)} onEdit={onEdit} />}
    </>
  );
}

function Forget({ label, forget, onEdit }: { label: string; forget: () => void; onEdit?: () => void }) {
  return (
    <button
      type="button"
      className="link danger"
      onClick={() => {
        forget();
        onEdit?.();
      }}
    >
      Forget the saved {label}
    </button>
  );
}

function Keep({ onClick }: { onClick: () => void }) {
  return (
    <button type="button" className="link" onClick={onClick}>
      Keep it
    </button>
  );
}
