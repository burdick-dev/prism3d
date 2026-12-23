import type { BrowserRuntime } from "@prism3d/shared/runtime";
import type { Camera } from "../fleet-data/printers";
import { type CameraBrowser, openCameraSocket } from "../overlay/camera-browser";
import { playPictures } from "../overlay/camera-pictures";
import { playVideo } from "../overlay/camera-video";
import { failedAs, failureResource, feedActive, type ReportFeed, rateQuery } from "./source";

interface Relay {
  readonly runtime: BrowserRuntime;
  readonly host: HTMLElement;
  readonly path: string;
  readonly revision: string;
  readonly kind: Camera["kind"];
  readonly fps: number;
}

function playMjpeg(image: HTMLImageElement, address: URL, relay: Relay, report: ReportFeed, browser: CameraBrowser) {
  let releaseDiagnosis: (() => void) | undefined;
  const release = playPictures(
    image,
    { url: address },
    (state) => {
      if (state !== "unreachable") {
        report(state);
        return;
      }
      report("unreachable");
      const diagnostic = relay.runtime.watch(failureResource(relay.path, relay.revision), (value) => {
        if (value.status === "ready") report(value.data);
      });
      releaseDiagnosis = diagnostic.unsubscribe;
    },
    browser,
  );
  return () => {
    releaseDiagnosis?.();
    release();
  };
}

function video(document: Document) {
  const node = document.createElement("video");
  node.muted = node.autoplay = node.playsInline = true;
  node.setAttribute("aria-label", "Live camera");
  return node;
}

function image(document: Document, snapshots: boolean) {
  const node = document.createElement("img");
  node.alt = snapshots ? "Camera snapshots" : "Live camera";
  node.draggable = false;
  return node;
}

function onSurface(relay: Relay, node: HTMLElement, play: () => () => void) {
  node.className = "printers-camera-media-frame";
  relay.host.replaceChildren(node);
  const stop = play();
  return () => {
    stop();
    node.remove();
  };
}

/** Media URLs use the installed API directory (including Supervisor ingress), never the camera's display URL. */
export function startRelay(relay: Relay, report: ReportFeed, browser: CameraBrowser = globalThis) {
  const { runtime, host, path, kind, fps } = relay;
  const base = runtime.apiBase("printers");
  if (!base || kind === "unsupported") return () => {};
  const document = host.ownerDocument;
  const mjpeg = kind === "mjpeg" || kind === "snapshot";
  const address = new URL(`${base}${path}/${mjpeg ? "mjpeg" : "stream"}${rateQuery(fps)}`, document.baseURI);
  let opened = false;
  const connect = () => {
    const socket = openCameraSocket(browser, address);
    opened = true;
    return socket;
  };
  if (mjpeg) {
    const node = image(document, kind === "snapshot");
    return onSurface(relay, node, () =>
      playMjpeg(
        node,
        address,
        relay,
        (state) => {
          if (state === "unreachable") node.remove();
          report(state);
        },
        browser,
      ),
    );
  }
  if (kind === "usb" || fps > 0) {
    const node = image(document, false);
    const mode = kind === "usb" ? "continuous-jpeg" : "capped-jpeg";
    return onSurface(relay, node, () =>
      playPictures(
        node,
        { connect, mode },
        (state) => {
          node.alt = state === "waiting" ? "Last camera frame" : "Live camera";
          if (!feedActive(state)) node.remove();
          report(state);
        },
        browser,
        failedAs,
      ),
    );
  }
  const node = video(document);
  return onSurface(relay, node, () =>
    playVideo(
      node,
      connect,
      (state) => {
        if (!feedActive(state)) node.remove();
        // A browser blocking WebSocket construction is not a disconnected camera.
        report(!opened && state === "unreachable" ? "unplayable" : state);
      },
      browser,
      failedAs,
    ),
  );
}
