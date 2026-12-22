import { useCameraViewsHere } from "../data/camera-views";
import { aboutCamera } from "../data/errors";
import type { FleetPrinter } from "../data/fleet-printer";
import type { Control } from "../data/printers";
import { CameraButton, CameraView } from "./camera";
import { feedLight } from "./feed-controls";
import { CautionMark, PlaceMessage } from "./place-message";

/**
 * The camera button in a reachable printer's card, on the printers page. A message about the
 * camera puts its caution mark on the button (Figma, Printer messages: Print monitoring is off).
 */
export function CardCameraButton({ printer }: { printer: FleetPrinter }) {
  const views = useCameraViewsHere();
  if (!views || !printer.camera) return null;
  const message = "snapshot" in printer ? undefined : printer.errors?.find(aboutCamera);
  const button = (
    <CameraButton name={printer.name} pressed={views.watching(printer.id)} onToggle={() => views.toggle(printer)} />
  );
  if (!message) return button;
  return (
    <span className="camera-flag">
      {button}
      <CautionMark error={message} />
    </span>
  );
}

/** The feed under the card's header while it is watched and not in the floating viewer, with any message about the camera under it. */
export function CardCameraFeed({
  printer,
  onControl,
}: {
  printer: FleetPrinter;
  onControl?: ((control: Control) => void) | undefined;
}) {
  const views = useCameraViewsHere();
  if (!views || !printer.camera || !views.watching(printer.id) || views.floating === printer.id) return null;
  const message = "snapshot" in printer ? undefined : printer.errors?.find(aboutCamera);
  return (
    <section className="card-camera" aria-label={`${printer.name} camera`}>
      <h3>Camera</h3>
      <CameraView
        printerId={printer.id}
        camera={printer.camera}
        light={"snapshot" in printer ? null : feedLight(printer, onControl)}
        onFloat={() => views.float(printer.id)}
      />
      {message ? <PlaceMessage error={message} /> : null}
    </section>
  );
}
