import { useEffect, useRef } from "react";
import {
  cameraCertificateMessage,
  cameraFailure,
  cameraPath,
  type FeedState,
  feedActive,
  playStream,
  rateQuery,
} from "../data/camera-stream";
import { playJpeg } from "../data/jpeg-stream";
import type { Camera } from "../data/printers";
import type { useZoom } from "./zoom";

function notShown(camera: Camera) {
  if (camera.shown.startsWith("rtsps:")) return "Prism3D can't show this kind of camera yet (RTSPS).";
  if (/\.m3u8$/i.test(camera.shown)) return "Prism3D can't show this kind of camera yet (HLS).";
  return "Prism3D can't show this camera's video format yet.";
}

/** What the status stands for: the feed's state, or the one reason a USB or snapshot camera gives instead. */
function shownAs(state: FeedState, camera: Camera) {
  if (camera.kind === "usb" && !feedActive(state)) return "usb-unavailable";
  if (camera.kind === "snapshot" && (state === "unsupported" || state === "page")) return "not-jpeg";
  return state;
}

function messageFor(shown: ReturnType<typeof shownAs>, camera: Camera) {
  return {
    "usb-unavailable": "USB camera unavailable. Check that it’s connected to the Prism3D host, then try again.",
    "not-jpeg": "That address did not return a JPEG. Check the camera URL in Edit printer.",
    connecting: "Connecting to the camera…",
    live: null,
    waiting: null,
    unreachable: "The camera could not be reached.",
    unsupported: notShown(camera),
    unplayable: "This browser can't play the camera's video.",
    page: "That address is a web page, not a camera stream. Edit the printer and enter the camera's stream address.",
    liveview: "The printer turned the camera away. Turn on LAN Mode Liveview in the printer's network settings.",
    certificate: cameraCertificateMessage,
  }[shown];
}

export function FeedStatus({ state, camera, onRetry }: { state: FeedState; camera: Camera; onRetry: () => void }) {
  const shown = shownAs(state, camera);
  const message = messageFor(shown, camera);
  if (!message) return null;
  const retry =
    state !== "connecting" &&
    (camera.kind === "usb" || camera.kind === "snapshot" || (state !== "unsupported" && state !== "page"));
  return (
    <div className="camera-status" role={state === "connecting" ? "status" : "alert"} data-state={shown}>
      <p>{message}</p>
      {retry ? (
        <button type="button" onClick={onRetry}>
          Try again
        </button>
      ) : null}
    </div>
  );
}

type AttemptProps = {
  printerId: string;
  fps: number;
  onState: (state: FeedState) => void;
  zoom: ReturnType<typeof useZoom> | null;
};

type FrameProps = AttemptProps & { visible: boolean; snapshots: boolean };

function zoomAttributes(zoom: AttemptProps["zoom"]) {
  return zoom ? { style: { transform: zoom.transform }, ...zoom.handlers } : undefined;
}

/** One playback attempt; retry remounts these frames without replacing the fullscreen surface. */
export function CameraFrames({ camera, state, ...attempt }: AttemptProps & { camera: Camera; state: FeedState }) {
  const visible = feedActive(state);
  if (camera.kind === "mjpeg" || camera.kind === "snapshot") {
    return <MjpegFrames {...attempt} visible={visible} snapshots={camera.kind === "snapshot"} />;
  }
  if (!visible || camera.kind === "unsupported") return null;
  const usb = camera.kind === "usb";
  if (usb || attempt.fps > 0) {
    return <JpegFrames {...attempt} buddy={camera.buddy} usb={usb} waiting={state === "waiting"} />;
  }
  return <StreamFrames {...attempt} buddy={camera.buddy} />;
}

function JpegFrames({
  printerId,
  onState,
  zoom,
  fps,
  buddy,
  usb,
  waiting,
}: AttemptProps & { buddy?: Camera["buddy"]; usb: boolean; waiting: boolean }) {
  const image = useRef<HTMLImageElement>(null);
  const binding = buddy?.printerId;
  const camera = buddy?.cameraId;
  useEffect(() => {
    const source = binding && camera ? { printerId: binding, cameraId: camera } : undefined;
    return image.current ? playJpeg(printerId, image.current, onState, { fps, buddy: source, usb }) : undefined;
  }, [printerId, onState, fps, binding, camera, usb]);
  return (
    <img
      ref={image}
      alt={waiting ? "Last camera frame" : "Live camera"}
      draggable={false}
      {...zoomAttributes(zoom)}
      onError={() => onState("unreachable")}
    />
  );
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

function MjpegFrames({ printerId, visible, onState, zoom, snapshots, fps }: FrameProps) {
  const image = useRef<HTMLImageElement>(null);
  const current = useRef(false);

  useEffect(() => {
    const shown = image.current;
    if (!shown) return;
    current.current = true;
    shown.src = `${cameraPath(printerId)}/mjpeg${rateQuery(fps)}`;
    return () => {
      current.current = false;
      // Taking an image out of the page doesn't stop the browser's request; clearing the source does.
      shown.removeAttribute("src");
    };
  }, [printerId, fps]);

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
      alt={snapshots ? "Camera snapshots" : "Live camera"}
      draggable={false}
      {...zoomAttributes(zoom)}
      onLoad={() => onState("live")}
      onError={diagnoseFailure}
    />
  );
}
