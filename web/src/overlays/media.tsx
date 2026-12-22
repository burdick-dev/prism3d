import { useEffect, useRef } from "react";
import { type Camera, cameraLayout } from "../workshop/data/camera";
import { type FeedState, feedActive, playVideo, rateQuery } from "../workshop/data/camera-stream";
import { playPictures } from "../workshop/data/jpeg-stream";

type Media = {
  camera: Pick<Camera, "kind" | "orientation" | "mjpeg_fallback">;
  token: string;
  fps: number;
};

type SocketFactory = (url: string) => WebSocket;

function connect(token: string, fps: number, fallback: boolean, open: SocketFactory) {
  const url = new URL(`/api/overlay/stream${rateQuery(fps)}`, window.location.origin);
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  if (fallback) url.searchParams.set("fallback", "true");
  try {
    const socket = open(url.href);
    socket.binaryType = "arraybuffer";
    socket.onopen = () => socket.send(token);
    return socket;
  } catch {
    return null;
  }
}

/** Reuse the camera decoders. Only this socket, never the workshop player
 * or its diagnostic requests, may be opened from the public document. */
export function playOverlay(host: HTMLElement, { camera, token, fps }: Media, open: SocketFactory) {
  let fallback = false;
  let retry: ReturnType<typeof setTimeout>;
  let stop: () => void;

  function play() {
    const h264 = !fallback && ["rtsp", "webrtc"].includes(camera.kind);
    const socket = () => connect(token, fps, fallback, open);
    if (h264 && !fps) {
      const video = document.createElement("video");
      video.muted = video.autoplay = video.playsInline = true;
      video.setAttribute("aria-label", "Camera");
      host.replaceChildren(video);
      stop = playVideo(socket, video, report);
    } else {
      const image = new Image();
      image.alt = "";
      image.onerror = () => report("unreachable");
      host.replaceChildren(image);
      const close = playPictures(socket(), image, report, !h264);
      stop = () => {
        image.onerror = null;
        close();
      };
    }
  }

  function report(state: FeedState) {
    if (feedActive(state)) return;
    host.replaceChildren();
    clearTimeout(retry);
    const alternative = !fallback && camera.mjpeg_fallback;
    if (alternative) fallback = true;
    // A decoder can fail synchronously, before it returns its cleanup.
    retry = setTimeout(
      () => {
        stop();
        play();
      },
      alternative ? 0 : 3000,
    );
  }

  play();
  return () => {
    stop();
    clearTimeout(retry);
    host.replaceChildren();
  };
}

export function OverlayMedia({ camera, token, fps }: Media) {
  const host = useRef<HTMLDivElement>(null);
  const { kind, mjpeg_fallback } = camera;
  useEffect(() => {
    if (!host.current) return;
    return playOverlay(host.current, { camera: { kind, mjpeg_fallback }, token, fps }, (url) => new WebSocket(url));
  }, [kind, mjpeg_fallback, token, fps]);
  return <div className="overlay-media" ref={host} style={cameraLayout(camera)} />;
}
