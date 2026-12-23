import { html, nothing } from "lit";
import { repeat } from "lit/directives/repeat.js";
import type { Printer } from "../../../fleet-data/printers";
import type { CameraTest } from "./check";

type Detected = NonNullable<Printer["camera_choices"]>["cameras"][number];

export function savedChoices(printer?: Printer) {
  const choices = printer?.camera_choices;
  const customUrl = printer?.camera_config?.custom ?? Boolean(printer?.camera);
  const saved = choices?.source ?? (customUrl ? "custom" : "automatic");
  const cameras = choices?.cameras ?? [];
  const automatic = cameras.find((item) => item.uid === choices?.automatic && item.kind);
  return { saved, cameras, automatic };
}

export function automaticHint(editing: boolean, selected: boolean, automatic?: Detected) {
  if (!editing) return "After you add the printer, Prism3D uses the first enabled camera it can show.";
  if (!automatic)
    return "No compatible cameras found. Prism3D checks again on reconnect and every minute. Monitoring is not affected.";
  return `Uses the first enabled camera Prism3D can show. ${selected ? "Now" : "Would use"}: ${automatic.name}.`;
}

export function specificHint(cameras: readonly Detected[], uid?: string) {
  if (uid && !cameras.some((item) => item.uid === uid && item.kind))
    return "The saved camera is unavailable. Prism3D hasn’t switched to another camera.";
  if (!cameras.length) return "No cameras to choose from.";
  return "Stays on this camera even if the printer reorders its list.";
}

function capability(camera: Detected) {
  if (!camera.enabled) return "Turned off on the printer";
  if (camera.kind === "webrtc")
    return camera.mjpeg_fallback ? "Live video · WebRTC · MJPEG fallback" : "Live video · WebRTC";
  if (camera.kind === "mjpeg" && camera.service.startsWith("webrtc"))
    return "Listed as WebRTC. Using its MJPEG video instead.";
  if (camera.service === "snapshot") return "Snapshots only. Can’t be shown yet.";
  if (!camera.kind) return "No supported local stream";
  return `Live video · ${camera.kind.toUpperCase()}`;
}

export function discoveredTest(test: CameraTest, printer: Printer, source: string) {
  const { cameras, automatic } = savedChoices(printer);
  const uid = source.startsWith("uid:") ? source.slice(4) : undefined;
  const selected = uid ? cameras.find((camera) => camera.uid === uid && camera.kind) : automatic;
  const target =
    selected && (uid || source === "automatic")
      ? ({ source: "discovered", printer_id: printer.id, ...(uid && { uid }) } as const)
      : undefined;
  const revision = `${selected?.uid ?? ""}:${printer.camera_choices?.revision ?? ""}`;
  return test.render(target, revision);
}

export function cameraList(
  cameras: readonly Detected[],
  uid: string | undefined,
  automatic: string | undefined,
  choose: (source: string) => void,
) {
  if (!cameras.length && !uid) return nothing;
  const missing = uid && !cameras.some((item) => item.uid === uid);
  return html`<div class="printers-editor-camera-options">
    ${
      missing
        ? html`<p class="printers-editor-camera-row printers-editor-hint">No longer listed by the printer
      <input type="hidden" name="camera_uid" value=${uid}></p>`
        : nothing
    }
    ${repeat(
      cameras,
      ({ uid }) => uid,
      (item) => html`<div class="printers-editor-camera-row">
      ${
        uid
          ? html`<label class="printers-editor-choice">
        <input type="radio" class="printers-editor-check" name="camera_uid" value=${item.uid}
          .checked=${uid === item.uid} ?disabled=${!item.kind && item.uid !== uid} @change=${() => choose(`uid:${item.uid}`)}>
        ${item.name}</label>`
          : html`<span>${item.name}</span>`
      }
      <span class="printers-editor-hint">${capability(item)}${automatic === item.uid ? " · In use" : ""}</span>
    </div>`,
    )}
  </div>`;
}
