import { useState } from "react";
import { CameraSurface } from "../card/camera";
import { type Camera, type DetectedCamera, rotated } from "../data/camera";
import type { Printer } from "../data/printers";
import { CameraField, CameraSharing, SnapshotField, SnapshotWarning } from "./camera-field";
import { useCameraRotation } from "./camera-rotation";
import { CameraOption, UsbCameraOption } from "./camera-source";
import { CameraTest } from "./camera-test";

function capability(camera: DetectedCamera) {
  if (!camera.enabled) return "Turned off on the printer";
  if (camera.kind === "webrtc") {
    return camera.mjpeg_fallback ? "Live video · WebRTC · MJPEG fallback" : "Live video · WebRTC";
  }
  if (camera.kind === "mjpeg" && camera.service.startsWith("webrtc")) {
    return "Listed as WebRTC. Using its MJPEG video instead.";
  }
  if (camera.service === "snapshot") return "Snapshots only. Can’t be shown yet.";
  if (!camera.kind) return "No supported local stream";
  return `Live video · ${camera.kind.toUpperCase()}`;
}

function automaticHint(editing: boolean, selected: boolean, automatic?: DetectedCamera) {
  if (!editing) return "After you add the printer, Prism3D uses the first enabled camera it can show.";
  if (!automatic)
    return "No compatible cameras found. Prism3D checks again on reconnect and every minute. Monitoring is not affected.";
  return `Uses the first enabled camera Prism3D can show. ${selected ? "Now" : "Would use"}: ${automatic.name}.`;
}

function Preview({ id, camera }: { id: string; camera: Camera }) {
  const [show, setShow] = useState(false);
  return (
    <div>
      <button type="button" className="link" aria-expanded={show} onClick={() => setShow(!show)}>
        {show ? "Hide preview" : "Show preview"}
      </button>
      {show ? (
        <CameraSurface
          printerId={id}
          camera={camera}
          zoomable={false}
          showFooter={camera.kind === "webrtc" || camera.kind === "usb"}
        />
      ) : (
        <p className="hint">Nothing loads here until you ask.</p>
      )}
    </div>
  );
}

function savedChoices(printer?: Printer) {
  const choices = printer?.camera_choices;
  const customUrl = printer?.camera_config?.custom ?? !!printer?.camera;
  const saved = choices?.source ?? (customUrl ? "custom" : "automatic");
  const cameras = choices?.cameras ?? [];
  const automatic = cameras.find((item) => item.uid === choices?.automatic && item.kind);
  const custom = saved === "custom" && customUrl ? printer?.camera : null;
  return { saved, cameras, automatic, custom };
}

function DiscoveredTest({ printer, source }: { printer: Printer; source: string }) {
  const { automatic, cameras } = savedChoices(printer);
  const uid = source.startsWith("uid:") ? source.slice(4) : undefined;
  const selected = uid ? cameras.find((camera) => camera.uid === uid && camera.kind) : automatic;
  if (!selected || (!uid && source !== "automatic")) return null;
  return (
    <CameraTest
      key={`${source}:${selected.uid}:${printer.camera_choices?.revision}`}
      target={{ source: "discovered", printer_id: printer.id, uid }}
    />
  );
}

/** Only a saved source can be previewed. Discovery never takes a draft URL or a printer key. */
export function MoonrakerCamera({ printer }: { printer?: Printer }) {
  const { saved, cameras, automatic, custom } = savedChoices(printer);
  const rotation = useCameraRotation(printer?.camera_rotation);
  const [initial] = useState(saved);
  const [source, choose] = useState(saved);
  const specific = source.startsWith("uid:");
  const uid = specific ? source.slice(4) : undefined;
  const [typed, setTyped] = useState(false);
  const edited = () => setTyped(true);
  const option = (value: string, label: string, hint: string, disabled = false) => (
    <CameraOption
      value={value}
      label={label}
      hint={hint}
      disabled={disabled}
      checked={value === "specific" ? specific : source === value}
      onChange={() => choose(value === "specific" ? `uid:${automatic?.uid}` : value)}
    />
  );
  return (
    <fieldset className="camera-sources">
      <legend>Camera</legend>
      {option("automatic", "Automatic", automaticHint(!!printer, source === "automatic", automatic))}
      {printer && (
        <>
          <input type="hidden" name="initial_camera_source" value={initial} />
          {option("specific", "A specific camera", specificHint(cameras, uid), !automatic && !specific)}
          <CameraList
            cameras={cameras}
            uid={uid}
            automatic={source === "automatic" ? automatic?.uid : undefined}
            choose={choose}
          />
          <DiscoveredTest printer={printer} source={source} />
        </>
      )}
      {option("custom", "Custom URL", "Use a camera address instead of the cameras the printer lists.")}
      {source === "custom" && (
        <div className="camera-custom">
          <CameraField
            saved={custom}
            required={!custom}
            printer={printer}
            changed={source !== initial}
            onEdit={edited}
          />
        </div>
      )}
      <UsbCameraOption initial={initial} source={source} choose={choose} />
      {option("disabled", "Disabled", "Prism3D won’t use a camera for this printer until you change this setting.")}
      <SelectedCamera
        key={source}
        printer={printer}
        source={source}
        changed={source !== initial}
        preview={saved === source && !typed}
        rotation={rotation}
        onEdit={edited}
      />
    </fieldset>
  );
}

type SelectedProps = {
  printer?: Printer | undefined;
  source: string;
  changed: boolean;
  preview: boolean;
  rotation: ReturnType<typeof useCameraRotation>;
  onEdit: () => void;
};

function SelectedCamera({ printer, source, changed, preview, rotation, onEdit }: SelectedProps) {
  if (source === "disabled") return changed && printer?.camera_config?.snapshot ? <SnapshotWarning /> : null;
  return (
    <>
      {source !== "custom" && <SnapshotField printer={printer} changed={changed} onEdit={onEdit} />}
      {rotation.field}
      <CameraSharing />
      {printer?.camera && preview && <Preview id={printer.id} camera={rotated(printer.camera, rotation.angle)} />}
    </>
  );
}

function specificHint(cameras: readonly DetectedCamera[], uid?: string) {
  if (uid && !cameras.some((item) => item.uid === uid && item.kind))
    return "The saved camera is unavailable. Prism3D hasn’t switched to another camera.";
  if (!cameras.length) return "No cameras to choose from.";
  return "Stays on this camera even if the printer reorders its list.";
}

function CameraList({
  cameras,
  uid,
  automatic,
  choose,
}: {
  cameras: readonly DetectedCamera[];
  uid?: string | undefined;
  automatic?: string | undefined;
  choose: (source: string) => void;
}) {
  if (!cameras.length && !uid) return null;
  const missing = uid && !cameras.some((item) => item.uid === uid);
  return (
    <div className="camera-options">
      {missing && (
        <p className="hint">
          No longer listed by the printer
          <input type="hidden" name="camera_uid" value={uid} />
        </p>
      )}
      {cameras.map((item) => (
        <div key={item.uid}>
          {uid ? (
            <label>
              <input
                type="radio"
                name="camera_uid"
                value={item.uid}
                checked={uid === item.uid}
                disabled={!item.kind && item.uid !== uid}
                onChange={() => choose(`uid:${item.uid}`)}
              />
              {item.name}
            </label>
          ) : (
            <span>{item.name}</span>
          )}
          <span className="hint">
            {capability(item)}
            {automatic === item.uid && " · In use"}
          </span>
        </div>
      ))}
    </div>
  );
}
