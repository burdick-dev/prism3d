import { useEffect, useRef } from "react";
import { cameraFailure, type FeedState, playStream } from "../data/camera-stream";
import type { Camera } from "../data/printers";
import type { useZoom } from "./zoom";

function notShown(camera: Camera) {
  if (camera.shown.startsWith("rtsps:")) return "Prism3D can't show this kind of camera yet (RTSPS).";
  if (/\.m3u8$/i.test(camera.shown)) return "Prism3D can't show this kind of camera yet (HLS).";
  return "Prism3D can't show this camera's video format yet.";
}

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

export function FeedStatus({ state, camera, onRetry }: { state: FeedState; camera: Camera; onRetry: () => void }) {
  const message = messageFor(state, camera);
  if (!message) return null;
  return (
    <div className="camera-status" role={state === "connecting" ? "status" : "alert"}>
      <p>{message}</p>
      {state === "unreachable" || state === "unplayable" || state === "liveview" ? (
        <button type="button" onClick={onRetry}>
          Try again
        </button>
      ) : null}
    </div>
  );
}

/** One playback attempt; retry remounts these frames without replacing the fullscreen surface. */
export function CameraFrames({
  printerId,
  camera,
  state,
  onState,
  zoom,
}: {
  printerId: string;
  camera: Camera;
  state: FeedState;
  onState: (state: FeedState) => void;
  zoom: ReturnType<typeof useZoom> | null;
}) {
  const video = useRef<HTMLVideoElement>(null);
  const image = useRef<HTMLImageElement>(null);
  const current = useRef(false);

  useEffect(() => {
    if (camera.kind === "rtsp" && video.current) return playStream(printerId, video.current, onState);
  }, [printerId, camera.kind, onState]);

  useEffect(() => {
    const shown = image.current;
    current.current = true;
    return () => {
      current.current = false;
      // Taking an image out of the page doesn't stop the browser's request; clearing the source does.
      shown?.removeAttribute("src");
    };
  }, []);

  if (state !== "connecting" && state !== "live") return null;
  const style = zoom ? { transform: zoom.transform } : undefined;
  if (camera.kind === "rtsp") {
    return <video ref={video} muted autoPlay playsInline aria-label="Live camera" style={style} {...zoom?.handlers} />;
  }
  if (camera.kind !== "mjpeg") return null;
  return (
    <img
      ref={image}
      src={`/api/printers/${encodeURIComponent(printerId)}/camera/mjpeg`}
      alt="Live camera"
      draggable={false}
      style={style}
      {...zoom?.handlers}
      onLoad={() => onState("live")}
      onError={() => {
        onState("unreachable");
        void cameraFailure(printerId).then((result) => {
          if (current.current) onState(result);
        });
      }}
    />
  );
}
