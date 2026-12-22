import { CameraSurface } from "../workshop/card/camera";
import { reachLabel } from "../workshop/card/job-state";
import { rotated } from "../workshop/data/camera";
import { type Printer, progressPercent, reach, secondsLeft } from "../workshop/data/printers";
import { CameraRate } from "../workshop/data/use-camera-layout";
import { type OverlayData, OverlayGraphics } from "./graphics";
import type { OverlayOptions } from "./options";
import "./media.css";

function nozzle(printer: Printer) {
  const head = printer.toolheads.find((tool) => tool.active || printer.toolheads.length === 1);
  return head?.temperature ?? printer.nozzle_temp ?? undefined;
}

/** Preview from the admin's existing fleet read; never issue a token to preview. */
export function previewData(printer: Printer): OverlayData {
  const state = reach(printer);
  const preparing = state === "printing" && printer.details?.preparing;
  const data: OverlayData = {
    name: printer.name,
    model: printer.model.name,
    status: preparing ? "Preparing" : reachLabel(state),
  };
  if (state === "offline") return data;
  data.nozzle = nozzle(printer);
  data.bed = printer.bed_temp ?? undefined;
  data.chamber = printer.chamber_temp ?? undefined;
  if (state === "idle") return data;
  data.file = printer.job_name?.split(/[/\\]/).pop()?.trim() || undefined;
  data.layer = printer.details?.layer ?? undefined;
  if (data.layer !== undefined) data.total_layers = printer.details?.total_layers ?? undefined;
  if (!preparing) {
    data.progress = progressPercent(printer) ?? undefined;
    data.left = secondsLeft(printer) ?? undefined;
  }
  return data;
}

type Preview = { printer: Printer; options: OverlayOptions; playing: boolean };

export function OverlayPreview({ printer, options, playing }: Preview) {
  const camera = printer.camera;
  return (
    <OverlayGraphics options={options} data={previewData(printer)}>
      {playing && options.video && camera && !camera.buddy && (
        <div className="overlay-media">
          <CameraRate value={options.fps}>
            <CameraSurface printerId={printer.id} camera={rotated(camera, printer.camera_rotation)} zoomable={false} />
          </CameraRate>
        </div>
      )}
    </OverlayGraphics>
  );
}
