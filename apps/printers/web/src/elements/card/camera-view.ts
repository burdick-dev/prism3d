import { runtimeFor } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { keyed } from "lit/directives/keyed.js";
import { cameraButton, cameraTileAction } from "../../camera/controls";
import { feedLight } from "../../camera/types";
import type { CameraCardMode, CameraPlayback } from "../../fleet-data/camera-fleet";
import { controlPrinter } from "../../fleet-data/commands";
import type { FleetPrinter } from "../../fleet-data/fleet-printer";
import { type Printer, reach } from "../../fleet-data/printers";
import { type PrusaLink, snapshotSource } from "../../fleet-data/prusa-links";
import { publication } from "../../fleet-data/publication";
import type { FleetLayout } from "../../settings/preferences";
import { prusaSnapshot } from "./sections";

export function cameraHeader(printer: FleetPrinter, open: boolean, change: (action: "toggle") => void) {
  if (!printer.camera || (!("snapshot" in printer) && reach(printer) === "offline")) return nothing;
  return cameraButton(printer.name, open, () => change("toggle"), "camera-button printers-card-camera-button");
}

export function cameraReturn(name: string, change: (action: "return") => void) {
  return cameraTileAction({
    focusTarget: "return",
    icon: "collapse",
    label: `Return to camera, ${name}`,
    onClick: () => change("return"),
    className: "printers-card-return",
  });
}

type CameraView = {
  layout: FleetLayout;
  mode: CameraCardMode;
  playback: CameraPlayback;
  interval: number;
  maxFps: number | null;
};

export function cardCamera(
  host: HTMLElement,
  printer: FleetPrinter,
  link: PrusaLink | undefined,
  view: CameraView,
  local?: Printer,
  operable = false,
) {
  const { layout, mode, playback, interval, maxFps } = view;
  const presentation =
    layout === "cameras" && mode !== "card" ? (!printer.camera || mode === "row" ? "row" : "tile") : "card";
  const hasSnapshot = Boolean(snapshotSource(printer, link ? new Map([[printer.id, link]]) : undefined));
  const light =
    local && !printer.camera?.buddy
      ? feedLight(
          local,
          operable
            ? (command) => {
                void controlPrinter(runtimeFor(host.ownerDocument), local, command);
              }
            : undefined,
        )
      : null;
  return html`<div class="printers-card-camera camera-fleet-item" data-camera-printer=${printer.id}>
    ${keyed(
      presentation,
      publication(host, "printers-camera", {
        attributes: { "printer-id": printer.id, presentation },
        properties: { printer, playback, interval, maxFps, light, hasSnapshot },
      }),
    )}
    ${presentation === "card" || (mode === "row" && printer.camera) ? nothing : prusaSnapshot(host, printer, link)}
  </div>`;
}
