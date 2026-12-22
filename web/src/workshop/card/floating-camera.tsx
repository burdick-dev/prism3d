import "./floating-camera.css";
import { CameraIdentity, CameraPrintOverlay } from "../cameras/camera-overlay";
import { useCanFloatCamera } from "../cameras/camera-viewport";
import { useFullScreen } from "../cameras/full-screen";
import { feedActive } from "../data/camera-stream";
import type { FleetPrinter } from "../data/fleet-printer";
import type { Camera } from "../data/printers";
import { type CameraOverlayView, CameraSurface } from "./camera";
import { FeedIcon, type FeedLight } from "./feed-controls";
import { useFloatingPlacement } from "./floating-camera-placement";
import { IconAction } from "./icon-action";

type ViewerProps = { printer: FleetPrinter; light: FeedLight; onDock: () => void };
const arrowKeys = "ArrowLeft ArrowRight ArrowUp ArrowDown";

/** One feed-only viewer. Replacing the printer gets fresh geometry and fresh playback. */
export function FloatingCamera(props: ViewerProps) {
  const canFloat = useCanFloatCamera();
  const camera = props.printer.camera;
  if (!camera || !canFloat) return null;
  return <Viewer key={props.printer.id} {...props} camera={camera} />;
}

function Viewer({ printer, light, onDock, camera }: ViewerProps & { camera: Camera }) {
  const placement = useFloatingPlacement();
  return (
    <section className="floating-camera" aria-label={`${printer.name} camera`} style={placement.place}>
      <CameraSurface
        printerId={printer.id}
        camera={camera}
        overlay={(view, state) => (
          <>
            <button
              type="button"
              className="floating-camera-move"
              aria-label="Move floating camera"
              aria-keyshortcuts={arrowKeys}
              aria-description="Use the arrow keys to move"
              {...placement.move}
            />
            <CameraIdentity printer={printer} />
            <FloatingControls view={view} onDock={onDock} canZoom={feedActive(state)} />
            <CameraPrintOverlay printer={printer} light={light} />
            <button
              type="button"
              className="floating-camera-resize"
              aria-label="Resize floating camera"
              aria-keyshortcuts={arrowKeys}
              aria-description="Use Right or Down to enlarge, and Left or Up to shrink"
              {...placement.resize}
            />
          </>
        )}
      />
    </section>
  );
}

function FloatingControls({
  view,
  onDock,
  canZoom,
}: {
  view: CameraOverlayView;
  onDock: () => void;
  canZoom: boolean;
}) {
  const screen = useFullScreen(view.feed);
  return (
    <div className="floating-camera-controls">
      <IconAction
        aria-label="Zoom in"
        hint="Zoom in"
        onClick={view.zoom.zoomIn}
        disabled={!canZoom || !view.zoom.canZoomIn}
      >
        <FeedIcon icon="zoomIn" />
      </IconAction>
      <IconAction
        aria-label="Full screen"
        aria-pressed={screen.full}
        hint={screen.full ? "Exit full screen" : "Full screen"}
        onClick={screen.toggle}
      >
        <FeedIcon icon="fullScreen" />
      </IconAction>
      <IconAction aria-label="Close" hint="Close" onClick={onDock}>
        <FeedIcon icon="close" />
      </IconAction>
    </div>
  );
}
