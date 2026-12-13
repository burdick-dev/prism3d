import "./camera.css";
import { type RefObject, useEffect, useRef, useState } from "react";
import { cameraFailure, type FeedState, playStream } from "../data/camera-stream";
import type { Camera } from "../data/printers";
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
 * A printer's live feed with its controls and footer, in a card or the floating viewer. Taking it
 * out of the page stops the feed.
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
  const [attempt, setAttempt] = useState(0);
  return (
    <>
      {/* A new camera, or Try again, starts a new feed, so nothing pending for the last one reaches it. */}
      <CameraFeed
        key={`${attempt} ${camera.kind} ${camera.shown}`}
        printerId={printerId}
        camera={camera}
        light={light}
        onFloat={onFloat}
        onRetry={() => setAttempt(attempt + 1)}
      />
      <p className="camera-footer">{footers[camera.kind]}</p>
    </>
  );
}

/** Why Prism3D does not show a camera yet: its address, or for an RTSP camera, its video. */
function notShown(camera: Camera) {
  if (camera.shown.startsWith("rtsps:")) return "Prism3D can't show this kind of camera yet (RTSPS).";
  if (/\.m3u8$/i.test(camera.shown)) return "Prism3D can't show this kind of camera yet (HLS).";
  return "Prism3D can't show this camera's video format yet.";
}

/** Turns the wheel over the feed into zoom, which the page would otherwise scroll by. */
function useWheelZoom(feed: RefObject<HTMLDivElement | null>, wheel: (event: WheelEvent) => void) {
  useEffect(() => {
    const node = feed.current;
    if (!node) return;
    const turned = (event: WheelEvent) => {
      event.preventDefault();
      wheel(event);
    };
    node.addEventListener("wheel", turned, { passive: false });
    return () => node.removeEventListener("wheel", turned);
  }, [feed, wheel]);
}

/** Plays an RTSP camera's stream in the video, and stops it when the feed leaves. */
function useStream(
  printerId: string,
  camera: Camera,
  video: RefObject<HTMLVideoElement | null>,
  setState: (state: FeedState) => void,
) {
  useEffect(() => {
    if (camera.kind !== "rtsp" || !video.current) return;
    return playStream(printerId, video.current, setState);
  }, [printerId, camera.kind, video, setState]);
}

// Taking an image out of the page does not stop its request; clearing its source does, so
// Prism3D sees the viewer leave.
function useImageRelease(image: RefObject<HTMLImageElement | null>) {
  useEffect(() => {
    const shown = image.current;
    return () => shown?.removeAttribute("src");
  }, [image]);
}

/** What the feed says over a state, or nothing while it is live. */
function messageFor(state: FeedState, camera: Camera) {
  return {
    connecting: "Connecting to the camera…",
    live: null,
    unreachable: "The camera could not be reached.",
    unsupported: notShown(camera),
    unplayable: "This browser can't play the camera's video.",
    page: "That address is a web page, not a camera stream. Edit the printer and enter the camera's stream address.",
    liveview: "The printer turned the camera away. Turn on LAN Mode Liveview in the printer's network settings.",
  }[state];
}

/** The status over the feed, with Try again when trying again could help. */
function FeedStatus({
  state,
  message,
  failed,
  onRetry,
}: {
  state: FeedState;
  message: string;
  failed: boolean;
  onRetry: () => void;
}) {
  return (
    <div className="camera-status" role={failed ? "alert" : "status"}>
      <p>{message}</p>
      {state === "unreachable" || state === "unplayable" || state === "liveview" ? (
        <button type="button" onClick={onRetry}>
          Try again
        </button>
      ) : null}
    </div>
  );
}

function CameraFeed({
  printerId,
  camera,
  light,
  onFloat,
  onRetry,
}: {
  printerId: string;
  camera: Camera;
  light: FeedLight;
  onFloat?: () => void;
  onRetry: () => void;
}) {
  const feed = useRef<HTMLDivElement>(null);
  const zoom = useZoom();
  useWheelZoom(feed, zoom.wheel);
  const [state, setState] = useState<FeedState>(camera.kind === "unsupported" ? "unsupported" : "connecting");
  const video = useRef<HTMLVideoElement>(null);
  const image = useRef<HTMLImageElement>(null);
  useStream(printerId, camera, video, setState);
  useImageRelease(image);

  const message = messageFor(state, camera);
  const failed = state !== "connecting" && state !== "live";

  return (
    <div ref={feed} className="camera-feed" aria-busy={state === "connecting"}>
      {/* The status sits behind the picture, so the first frame covers it in any browser. */}
      {message ? <FeedStatus state={state} message={message} failed={failed} onRetry={onRetry} /> : null}
      {camera.kind === "rtsp" && !failed ? (
        <video
          ref={video}
          muted
          autoPlay
          playsInline
          aria-label="Live camera"
          style={{ transform: zoom.transform }}
          {...zoom.handlers}
        />
      ) : null}
      {camera.kind === "mjpeg" && !failed ? (
        <img
          ref={image}
          src={`/api/printers/${encodeURIComponent(printerId)}/camera/mjpeg`}
          alt="Live camera"
          draggable={false}
          style={{ transform: zoom.transform }}
          {...zoom.handlers}
          onLoad={() => setState("live")}
          onError={() => {
            // Unreachable at once, with Try again, and more exact if Prism3D can say why.
            setState("unreachable");
            void cameraFailure(printerId).then(setState);
          }}
        />
      ) : null}
      {state === "live" ? <span className="camera-live">Live</span> : null}
      {failed ? null : <FeedControls zoom={zoom} light={light} onFloat={onFloat} feed={feed} />}
    </div>
  );
}
