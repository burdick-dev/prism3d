import "./camera.css";
import { type ReactNode, type RefObject, useEffect, useRef, useState } from "react";
import { cameraLayout } from "../data/camera";
import type { FeedState } from "../data/camera-stream";
import type { Camera } from "../data/printers";
import { CameraFrames, FeedStatus } from "./camera-media";
import { FeedControls, type FeedLight } from "./feed-controls";
import { useZoom } from "./zoom";

/** The camera button beside the card menu (Figma frame 26). Pressed while the feed shows. */
export function CameraButton({ name, pressed, onToggle }: { name: string; pressed: boolean; onToggle: () => void }) {
  return (
    <button
      type="button"
      className="icon-button camera-button"
      aria-label={`Camera on ${name}`}
      aria-pressed={pressed}
      onClick={onToggle}
    >
      <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
        <path
          d="M2.5 5h2.2l1.2-1.6h4.2L11.3 5h2.2v7.5h-11z"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.3"
          strokeLinejoin="round"
        />
        <circle cx="8" cy="8.6" r="2.1" fill="none" stroke="currentColor" strokeWidth="1.3" />
      </svg>
    </button>
  );
}

const footers: Record<Camera["kind"], string> = {
  rtsp: "RTSP · through Prism3D · about a second behind",
  mjpeg: "MJPEG · through Prism3D",
  unsupported: "Not shown yet",
};

/**
 * A printer's live feed with the standard card controls and footer.
 */
export function CameraView({
  printerId,
  camera,
  light,
  onFloat,
}: {
  printerId: string;
  camera: Camera;
  light: FeedLight;
  onFloat?: () => void;
}) {
  return (
    <>
      <CameraSurface
        printerId={printerId}
        camera={camera}
        overlay={({ zoom, feed }, state) => (
          <>
            {state === "live" ? <span className="camera-live">Live</span> : null}
            {state === "connecting" || state === "live" ? (
              <FeedControls zoom={zoom} light={light} onFloat={onFloat} feed={feed} />
            ) : null}
          </>
        )}
      />
      <p className="camera-footer">{camera.buddy ? "Buddy3D · Local RTSP through Prism3D" : footers[camera.kind]}</p>
    </>
  );
}

export type CameraOverlayView = { zoom: ReturnType<typeof useZoom>; feed: RefObject<HTMLDivElement | null> };

type CameraSurfaceProps = {
  printerId: string;
  camera: Camera;
  overlay?: (view: CameraOverlayView, state: FeedState) => ReactNode;
  zoomable?: boolean;
};

/** The media and its connecting/error/retry state, without any default card chrome. */
export function CameraSurface(props: CameraSurfaceProps) {
  const { printerId, camera } = props;
  return <CameraFeed key={`${printerId} ${camera.kind} ${camera.orientation?.revision ?? camera.shown}`} {...props} />;
}

/** Turns the wheel over the feed into zoom, which the page would otherwise scroll by. */
function useWheelZoom(feed: RefObject<HTMLDivElement | null>, wheel: ((event: WheelEvent) => void) | null) {
  useEffect(() => {
    const node = feed.current;
    if (!node || !wheel) return;
    const turned = (event: WheelEvent) => {
      event.preventDefault();
      wheel(event);
    };
    node.addEventListener("wheel", turned, { passive: false });
    return () => node.removeEventListener("wheel", turned);
  }, [feed, wheel]);
}

function CameraFeed({ printerId, camera, overlay, zoomable = true }: CameraSurfaceProps) {
  const feed = useRef<HTMLDivElement>(null);
  const zoom = useZoom();
  const mediaZoom = camera.orientation ? { ...zoom, transform: `${zoom.transform} var(--camera-transform)` } : zoom;
  useWheelZoom(feed, zoomable ? zoom.wheel : null);
  const [state, setState] = useState<FeedState>(camera.kind === "unsupported" ? "unsupported" : "connecting");
  const [attempt, setAttempt] = useState(0);
  function retry() {
    setState("connecting");
    setAttempt((value) => value + 1);
  }

  return (
    <div
      ref={feed}
      className="camera-feed"
      style={cameraLayout(camera)}
      data-oriented={!!camera.orientation}
      data-zoomable={zoomable}
      aria-busy={state === "connecting"}
    >
      {/* The status sits behind the picture, so the first frame covers it in any browser. */}
      <FeedStatus state={state} camera={camera} onRetry={retry} />
      <CameraFrames
        key={attempt}
        printerId={printerId}
        camera={camera}
        state={state}
        onState={setState}
        zoom={zoomable ? mediaZoom : null}
      />
      {overlay?.({ zoom, feed }, state)}
    </div>
  );
}
