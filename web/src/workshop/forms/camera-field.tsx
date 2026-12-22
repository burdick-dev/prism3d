import { useState } from "react";
import { Field, Select } from "../../ui";
import type { Camera, Printer } from "../data/printers";
import { useCameraRotation } from "./camera-rotation";
import { CameraOption, UsbCameraOption } from "./camera-source";
import { CameraTest } from "./camera-test";
import { type CameraProps, useCameraAddress, useCameraFormat } from "./use-camera-format";

/** These are shared printer settings, never a personal Prusa Connect camera. */
export function LocalCamera({ protocol, printer }: { protocol?: string | undefined; printer?: Printer }) {
  if (protocol !== "prusalink" && protocol !== "bambu") return null;
  return <LocalSources key={protocol} printer={printer} builtIn={protocol === "bambu"} />;
}

function LocalSources({ printer, builtIn }: { printer?: Printer | undefined; builtIn: boolean }) {
  const config = printer?.camera_config;
  const rotation = useCameraRotation(printer?.camera_rotation);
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
      {!local && <SnapshotField key={source} printer={printer} changed={source !== initial} />}
      {rotation.field}
      <CameraSharing />
    </fieldset>
  );
}

function LocalAddress({
  printer,
  builtIn,
  changed,
}: {
  printer?: Printer | undefined;
  builtIn: boolean;
  changed: boolean;
}) {
  const config = printer?.camera_config;
  const custom = config?.custom ?? !builtIn;
  return (
    <div className="camera-custom">
      <CameraField saved={custom ? printer?.camera : null} printer={printer} builtIn={builtIn} changed={changed} />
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
      may be shared as finish photos. Camera addresses aren’t shown to viewers. Changing the printer connection, camera,
      snapshot URL or rotation resets plate calibration and removes its reference photos.
    </p>
  );
}

function ForgetCamera({ printer, keep }: { printer?: Printer | undefined; keep: () => void }) {
  return (
    <>
      <p className="forget">
        <input type="hidden" name="forget_camera" value="1" />
        <input type="hidden" name="camera" value="" />
        The saved camera and its snapshot URL will be forgotten when you save. <Keep onClick={keep} />
      </p>
      {printer && (
        <CameraTest key={printer.connection_revision} target={{ source: "builtin", printer_id: printer.id }} />
      )}
    </>
  );
}

export function CameraField(props: CameraProps) {
  const { saved, printer, builtIn, required, changed, onEdit } = props;
  const [forget, setForget] = useState(false);
  const format = useCameraFormat(props);
  if (forget) return <ForgetCamera printer={builtIn ? printer : undefined} keep={() => setForget(false)} />;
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
        onChange={(event) => format.change(event.target.value)}
      />
      {saved && !format.replacing && <Forget label="camera" forget={() => setForget(true)} onEdit={onEdit} />}
      <CameraFormat format={format} />
      <SnapshotField printer={printer} changed={changed || format.replacing} jpeg={format.jpeg} onEdit={onEdit} />
    </>
  );
}

function CameraFormat({ format }: { format: ReturnType<typeof useCameraFormat> }) {
  return (
    <>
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
      {format.target && <CameraTest key={format.key} target={format.target} />}
    </>
  );
}

function cameraHint(saved?: Camera | null, builtIn?: boolean) {
  if (saved) return "A camera is saved. Leave this empty to keep it, or enter a new address.";
  const formats = "RTSP, MJPEG or a JPEG snapshot URL.";
  return builtIn ? `${formats} Leave empty to use the built-in camera.` : formats;
}

type SnapshotProps = {
  printer?: Printer | undefined;
  changed?: boolean;
  jpeg?: boolean;
  onEdit?: (() => void) | undefined;
};

export function SnapshotWarning() {
  return <p className="hint">Changing the camera clears the saved snapshot URL.</p>;
}

export function SnapshotField({ printer, changed, jpeg, onEdit }: SnapshotProps) {
  const saved = printer?.camera_config?.snapshot;
  return (
    <>
      {saved && (jpeg || changed) && <SnapshotWarning />}
      {!jpeg && <SnapshotAddress printer={changed ? undefined : printer} onEdit={onEdit} />}
    </>
  );
}

function SnapshotAddress({ printer, onEdit }: Pick<SnapshotProps, "printer" | "onEdit">) {
  const saved = printer?.camera_config?.snapshot;
  const [forget, setForget] = useState(false);
  const { address, enter, revision } = useCameraAddress();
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
          enter(event.target.value);
          onEdit?.();
        }}
      />
      {saved && !address && <Forget label="snapshot URL" forget={() => setForget(true)} onEdit={onEdit} />}
      {address ? (
        <CameraTest key={revision} snapshot target={{ source: "url", camera_kind: "snapshot" }} />
      ) : (
        <SavedSnapshotTest printer={printer} />
      )}
    </>
  );
}

function SavedSnapshotTest({ printer }: { printer?: Printer | undefined }) {
  if (!printer?.camera_config?.snapshot) return null;
  return (
    <CameraTest key={printer.camera?.still_revision} snapshot target={{ source: "snapshot", printer_id: printer.id }} />
  );
}

function Forget({ label, forget, onEdit }: { label: string; forget: () => void; onEdit?: (() => void) | undefined }) {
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
