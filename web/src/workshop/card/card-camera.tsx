import { useCameraViewsHere } from "../data/camera-views";
import type { Control, Printer } from "../data/printers";
import { CameraButton, CameraView } from "./camera";
import { feedLight } from "./feed-controls";

/** The camera button in a reachable printer's card, on the printers page. */
export function CardCameraButton({ printer }: { printer: Printer }) {
  const views = useCameraViewsHere();
  if (!views || !printer.camera) return null;
  return (
    <CameraButton name={printer.name} pressed={views.watching(printer.id)} onToggle={() => views.toggle(printer)} />
  );
}

/** The feed under the card's header while it is watched and not in the floating viewer. */
export function CardCameraFeed({ printer, onControl }: { printer: Printer; onControl?: (control: Control) => void }) {
  const views = useCameraViewsHere();
  if (!views || !printer.camera || !views.watching(printer.id) || views.floating === printer.id) return null;
  return (
    <section className="card-camera" aria-label={`${printer.name} camera`}>
      <h3>Camera</h3>
      <CameraView
        printerId={printer.id}
        camera={printer.camera}
        light={feedLight(printer, onControl)}
        onFloat={() => views.float(printer.id)}
      />
    </section>
  );
}
