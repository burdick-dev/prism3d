import { useEffect, useRef } from "react";
import { cameraCertificateMessage, cameraFailure, cameraPath, type FeedState, playStream } from "../data/camera-stream";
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
    certificate: cameraCertificateMessage,
  }[state];
}

export function FeedStatus({ state, camera, onRetry }: { state: FeedState; camera: Camera; onRetry: () => void }) {
  const message = messageFor(state, camera);
  if (!message) return null;
  return (
    <div className="camera-status" role={state === "connecting" ? "status" : "alert"}>
      <p>{message}</p>
      {state === "unreachable" || state === "unplayable" || state === "liveview" || state === "certificate" ? (
        <button type="button" onClick={onRetry}>
          Try again
        </button>
      ) : null}
    </div>
  );
}

type AttemptProps = {
  printerId: string;
  onState: (state: FeedState) => void;
  zoom: ReturnType<typeof useZoom> | null;
};

type FrameProps = AttemptProps & { visible: boolean };

function zoomAttributes(zoom: AttemptProps["zoom"]) {
  return zoom ? { style: { transform: zoom.transform }, ...zoom.handlers } : undefined;
}

/** One playback attempt; retry remounts these frames without replacing the fullscreen surface. */
export function CameraFrames({ camera, state, ...attempt }: AttemptProps & { camera: Camera; state: FeedState }) {
  const visible = state === "connecting" || state === "live";
  if (camera.kind === "mjpeg") return <MjpegFrames {...attempt} visible={visible} />;
  if (visible && (camera.kind === "rtsp" || camera.kind === "webrtc")) {
    return <StreamFrames {...attempt} buddy={camera.buddy} />;
  }
  return null;
}

function StreamFrames({ printerId, onState, zoom, buddy }: AttemptProps & { buddy?: Camera["buddy"] }) {
  const video = useRef<HTMLVideoElement>(null);
  const binding = buddy?.printerId;
  const camera = buddy?.cameraId;

  useEffect(() => {
    if (!video.current) return;
    const source = binding && camera ? { printerId: binding, cameraId: camera } : undefined;
    return playStream(printerId, video.current, onState, source);
  }, [printerId, onState, binding, camera]);

  return <video ref={video} muted autoPlay playsInline aria-label="Live camera" {...zoomAttributes(zoom)} />;
}

function MjpegFrames({ printerId, visible, onState, zoom }: FrameProps) {
  const image = useRef<HTMLImageElement>(null);
  const current = useRef(false);

  useEffect(() => {
    const shown = image.current;
    if (!shown) return;
    current.current = true;
    shown.src = `${cameraPath(printerId)}/mjpeg`;
    return () => {
      current.current = false;
      // Taking an image out of the page doesn't stop the browser's request; clearing the source does.
      shown.removeAttribute("src");
    };
  }, [printerId]);

  function diagnoseFailure() {
    onState("unreachable");
    void cameraFailure(printerId).then((result) => {
      if (current.current) onState(result);
    });
  }

  // Keep the attempt mounted while the picture is hidden so its failure can still be diagnosed.
  if (!visible) return null;
  return (
    <img
      ref={image}
      alt="Live camera"
      draggable={false}
      {...zoomAttributes(zoom)}
      onLoad={() => onState("live")}
      onError={diagnoseFailure}
    />
  );
}
