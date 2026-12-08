import "./camera.css";
import { useEffect, useId, useRef, useState } from "react";
import { cameraFailure, type FeedState, playStream } from "../data/camera-stream";
import type { Camera } from "../data/printers";

/** The camera button beside the card menu (Figma frame 25), and the dialog it opens. */
export function CameraButton({ printerId, name, camera }: { printerId: string; name: string; camera: Camera }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button type="button" className="icon-button" aria-label={`Camera on ${name}`} onClick={() => setOpen(true)}>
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
      {open ? <CameraDialog printerId={printerId} name={name} camera={camera} onClose={() => setOpen(false)} /> : null}
    </>
  );
}

const footers: Record<Camera["kind"], string> = {
  rtsp: "RTSP · through Prism3D · about a second behind",
  mjpeg: "MJPEG · through Prism3D",
  unsupported: "Not shown yet",
};

/**
 * The live feed in a native modal dialog. ×, Escape, or a click outside closes it, and closing
 * stops the feed. Focus returns to the camera button.
 */
function CameraDialog({
  printerId,
  name,
  camera,
  onClose,
}: {
  printerId: string;
  name: string;
  camera: Camera;
  onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    const node = dialog.current;
    if (node && !node.open) node.showModal();
    return () => {
      if (node?.open) node.close();
      opener?.focus();
    };
  }, []);

  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: a click on the backdrop closes; Escape closes through onCancel.
    <dialog
      ref={dialog}
      aria-labelledby={titleId}
      className="dialog camera-dialog"
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onClick={(event) => event.target === event.currentTarget && onClose()}
    >
      <header>
        <h2 id={titleId}>{name} camera</h2>
        <button type="button" className="icon-button" aria-label="Close the camera" onClick={onClose}>
          <span aria-hidden="true">×</span>
        </button>
      </header>
      {/* A new camera, or Try again, starts a new feed, so nothing pending for the last one reaches it. */}
      <CameraFeed
        key={`${attempt} ${camera.kind} ${camera.shown}`}
        printerId={printerId}
        camera={camera}
        onRetry={() => setAttempt(attempt + 1)}
      />
      <p className="camera-footer">{footers[camera.kind]}</p>
    </dialog>
  );
}

/** Why Prism3D does not show a camera yet: its address, or for an RTSP camera, its video. */
function notShown(camera: Camera) {
  if (camera.shown.startsWith("rtsps:")) return "Prism3D can't show this kind of camera yet (RTSPS).";
  if (/\.m3u8$/i.test(camera.shown)) return "Prism3D can't show this kind of camera yet (HLS).";
  return "Prism3D can't show this camera's video format yet.";
}

function CameraFeed({ printerId, camera, onRetry }: { printerId: string; camera: Camera; onRetry: () => void }) {
  const [state, setState] = useState<FeedState>(camera.kind === "unsupported" ? "unsupported" : "connecting");
  const video = useRef<HTMLVideoElement>(null);
  const image = useRef<HTMLImageElement>(null);

  useEffect(() => {
    if (camera.kind !== "rtsp" || !video.current) return;
    return playStream(printerId, video.current, setState);
  }, [printerId, camera.kind]);

  // Taking an image out of the page does not stop its request; clearing its source does, so
  // Prism3D sees the viewer leave.
  useEffect(() => {
    const shown = image.current;
    return () => shown?.removeAttribute("src");
  }, []);

  const message = {
    connecting: "Connecting to the camera…",
    live: null,
    unreachable: "The camera could not be reached.",
    unsupported: notShown(camera),
    unplayable: "This browser can't play the camera's video.",
    page: "That address is a web page, not a camera stream. Edit the printer and enter the camera's stream address.",
    liveview: "The printer turned the camera away. Turn on LAN Mode Liveview in the printer's network settings.",
  }[state];
  const failed = state !== "connecting" && state !== "live";

  return (
    <div className="camera-feed" aria-busy={state === "connecting"}>
      {/* The status sits behind the picture, so the first frame covers it in any browser. */}
      {message ? (
        <div className="camera-status" role={failed ? "alert" : "status"}>
          <p>{message}</p>
          {state === "unreachable" || state === "unplayable" || state === "liveview" ? (
            <button type="button" onClick={onRetry}>
              Try again
            </button>
          ) : null}
        </div>
      ) : null}
      {camera.kind === "rtsp" && !failed ? (
        <video ref={video} muted autoPlay playsInline aria-label="Live camera" />
      ) : null}
      {camera.kind === "mjpeg" && !failed ? (
        <img
          ref={image}
          src={`/api/printers/${encodeURIComponent(printerId)}/camera/mjpeg`}
          alt="Live camera"
          onLoad={() => setState("live")}
          onError={() => {
            // Unreachable at once, with Try again, and more exact if Prism3D can say why.
            setState("unreachable");
            void cameraFailure(printerId).then(setState);
          }}
        />
      ) : null}
      {state === "live" ? <span className="camera-live">Live</span> : null}
    </div>
  );
}
