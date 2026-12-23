import { html, nothing } from "lit";
import { cameraLight, cameraTileAction } from "../../camera/controls";
import type { CameraAction, FeedLight } from "../../camera/types";
import { clockAt } from "../../fleet-data/card-text";
import {
  type FleetPrinter,
  type PersonalPrinter,
  snapshotCheck,
  snapshotTimeLeft,
} from "../../fleet-data/fleet-printer";
import { formatLeft, type Printer, progressPercent, type Reach, reach, secondsLeft } from "../../fleet-data/printers";

const reachLabels: Record<Reach, string> = {
  printing: "Printing",
  paused: "Paused",
  finished: "Finished",
  stopped: "Stopped",
  failed: "Failed",
  offline: "Offline",
  idle: "Idle",
};

function cameraStatus(printer: FleetPrinter) {
  if ("snapshot" in printer) return printer.reading;
  const tone = reach(printer);
  const label = printer.details?.preparing && tone === "printing" ? "Preparing" : reachLabels[tone];
  return { tone, label };
}

export function cameraIdentity(printer: FleetPrinter, showCard?: () => void) {
  const { tone, label } = cameraStatus(printer);
  return html`<div class="printers-camera-identity" data-state=${tone}>
    <div class="printers-camera-identity-pill">
      <i class="printers-camera-identity-dot" aria-hidden="true"></i>
      <h2 class="printers-camera-identity-name" title=${printer.name} tabindex="0">${printer.name}</h2>
      <span class="printers-camera-identity-state">${label}</span>
    </div>
    ${showCard ? cameraNotice(printer, showCard) : nothing}
  </div>`;
}

function joinFacts(...facts: readonly (string | null | undefined)[]) {
  return facts.filter(Boolean).join(" · ");
}

function jobDetail(printer: Printer) {
  const { layer, total_layers: total } = printer.details ?? {};
  const layers = layer != null && total != null ? `Layer ${layer} of ${total}` : null;
  return joinFacts(printer.job_name?.trim(), layers);
}

function snapshotFacts({ remaining, progress, snapshot }: PersonalPrinter) {
  return {
    headline:
      joinFacts(progress == null ? null : `${progress}%`, remaining == null ? null : snapshotTimeLeft(remaining)) ||
      "Buddy3D",
    detail: `Prusa Connect · ${snapshotCheck(snapshot)}`,
    progress,
  };
}

function jobFacts(printer: Printer) {
  const state = reach(printer);
  if (state === "idle") return { headline: "Ready to print", detail: "No active job", progress: null };
  if (state === "offline") return { headline: "Not reporting", detail: "", progress: null };
  const detail = jobDetail(printer);
  const preparing = state === "printing" && printer.details?.preparing;
  if (preparing) return { headline: preparing, detail, progress: null };
  const progress = progressPercent(printer);
  const left = secondsLeft(printer);
  const time = left == null ? null : formatLeft(left).replace(/ m\b/, " min");
  return {
    progress,
    headline: joinFacts(progress == null ? null : `${progress}%`, time) || reachLabels[state],
    detail,
  };
}

export function cameraPrintOverlay(printer: FleetPrinter, light: FeedLight) {
  const { headline, detail, progress } = "snapshot" in printer ? snapshotFacts(printer) : jobFacts(printer);
  return html`<div class="printers-camera-print-overlay">
    <div class="printers-camera-print-facts">
      <p class="printers-camera-print-headline">${headline}</p>
      ${detail ? html`<p class="printers-camera-print-detail" title=${detail}>${detail}</p>` : nothing}
    </div>
    ${cameraLight(light, true)}
    ${
      progress == null
        ? nothing
        : html`<div class="printers-camera-print-progress" role="progressbar"
      aria-label="Job progress" aria-valuenow=${progress} aria-valuemin="0" aria-valuemax="100">
      <span class="printers-camera-print-bar" style=${`width:${progress}%`}></span>
    </div>`
    }
  </div>`;
}

function cameraNotice(printer: FleetPrinter, open: () => void) {
  const count = "snapshot" in printer ? 0 : (printer.errors?.length ?? 0);
  if (!count) return nothing;
  const text = `${count} ${count === 1 ? "notice" : "notices"}`;
  return html`<button type="button" class="printers-camera-notice" aria-label=${`${text}, ${printer.name}`} @click=${open}>
    <span aria-hidden="true">▲</span> ${text}
  </button>`;
}

function snapshotStatus({ reading, progress, remaining, snapshot }: PersonalPrinter) {
  return joinFacts(
    reading.label,
    progress == null ? null : `${progress}%`,
    remaining == null ? null : snapshotTimeLeft(remaining),
    "Prusa Connect",
    snapshotCheck(snapshot),
  );
}

function rowStatus(printer: Printer) {
  const state = reach(printer);
  if (state === "offline" && printer.offline_since != null) return `Offline since ${clockAt(printer.offline_since)}`;
  if (state === "finished") {
    const at = printer.job_ended_at != null ? ` ${clockAt(printer.job_ended_at)}` : "";
    return `Finished${at} · Clear the plate`;
  }
  if (state === "idle") return "Idle · Ready to print";
  const progress = progressPercent(printer);
  const left = secondsLeft(printer);
  return joinFacts(
    reachLabels[state],
    progress == null ? null : `${progress}%`,
    left == null ? null : formatLeft(left),
  );
}

export function cameraStatusRow(printer: FleetPrinter, hasSnapshot: boolean, action: (action: CameraAction) => void) {
  const { camera, name } = printer;
  const personal = "snapshot" in printer;
  const tone = personal ? printer.reading.tone : reach(printer);
  const showCard = () => action("show-card");
  return html`<article class="printers-camera-row" ?data-snapshot=${personal || hasSnapshot} aria-label=${name}>
    <h2 class="printers-camera-row-name" title=${name}>
      <span class="printers-camera-row-dot" data-state=${tone} aria-hidden="true"></span>${name}
    </h2>
    <p class="printers-camera-row-status">${personal ? snapshotStatus(printer) : rowStatus(printer)}</p>
    <div class="printers-camera-tile-actions" data-row>
      ${cameraNotice(printer, showCard)}
      ${
        camera
          ? cameraTileAction({
              icon: "reopen",
              label: `Open camera, ${name}`,
              focusTarget: "reopen",
              onClick: () => action("reopen"),
            })
          : html`
        ${hasSnapshot ? nothing : html`<span class="printers-camera-no-camera-label">No camera</span>`}
        ${cameraTileAction({ icon: "card", label: `Show full card, ${name}`, focusTarget: "show-card", onClick: showCard })}
      `
      }
    </div>
  </article>`;
}
