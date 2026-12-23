import { expect, test } from "bun:test";
import { BrowserRuntime } from "@prism3d/shared/runtime";
import type { CameraBrowser, CameraSocket } from "../../overlay/camera-browser";
import { startRelay } from "../relay";
import { cameraLayout, cameraPath, type FeedState, failedAs } from "../source";

function relay() {
  const runtime = new BrowserRuntime({
    installed: [{ id: "printers", apiBase: "/api/printers" }],
    ingressPath: "/ingress",
  });
  const container = document.createElement("div");
  const states: FeedState[] = [];
  const sockets: Socket[] = [];
  class Socket implements CameraSocket {
    binaryType: BinaryType = "blob";
    onclose = null;
    onerror = null;
    onopen = null;
    onmessage: ((event: MessageEvent) => void) | null = null;
    closed = false;

    constructor(readonly url: URL) {
      sockets.push(this);
    }

    close() {
      this.closed = true;
    }
    send() {}
  }
  const browser: CameraBrowser = {
    WebSocket: Socket,
    window: {},
    URL,
    setTimeout,
    clearTimeout,
  };
  return { runtime, host: container, revision: "source", browser, states, sockets };
}

test("limited Buddy3D uses the private ingress relay and preserves its reported failure", () => {
  const view = relay();
  const path = cameraPath("atlas", { printerId: "private/local", cameraId: "binding" });
  const stop = startRelay({ ...view, path, kind: "rtsp", fps: 1 }, (state) => view.states.push(state), view.browser);
  try {
    const socket = view.sockets[0];
    if (!socket) throw new Error("Expected the camera's capped JPEG transport");
    expect(socket.url.pathname).toBe("/ingress/api/printers/prusa-connect/private%2Flocal/camera/binding/stream");
    expect(socket.url.protocol).toBe("ws:");
    expect(socket.url.searchParams.get("fps")).toBe("1");
    socket.onmessage?.(new MessageEvent("message", { data: '{"error":"certificate"}' }));
    expect(view.states).toEqual(["certificate"]);
    expect(socket.closed).toBe(true);
  } finally {
    stop();
  }
});

test.each([
  ["webrtc", 5, "ws://localhost/ingress/api/printers/atlas/camera/stream?fps=5"],
  ["usb", 0, "ws://localhost/ingress/api/printers/atlas/camera/stream"],
] as const)("the %s player opens the full owner relay URL at the requested frame rate", (kind, fps, expected) => {
  const view = relay();
  const stop = startRelay({ ...view, path: cameraPath("atlas"), kind, fps }, () => {}, view.browser);
  try {
    expect(view.sockets[0]?.url.href).toBe(expected);
  } finally {
    stop();
  }
});

test.each([
  ["liveview", "liveview"],
  ["page", "page"],
  ["unsupported", "unsupported"],
  ["certificate", "certificate"],
  ["live", "unreachable"],
  [undefined, "unreachable"],
  ["unknown-server-code", "unreachable"],
] as const)("relay failure %s cannot overwrite the player with a client-only state", (code, state) => {
  expect(failedAs(code)).toBe(state);
});

test("quarter turns exchange the camera's aspect and media dimensions without changing its flips", () => {
  expect(cameraLayout({ rotation: 90, flip_horizontal: true, flip_vertical: false, aspect_ratio: "4:3" })).toEqual({
    "--camera-transform": "rotate(90deg) scale(-1, 1)",
    "--camera-ratio": "3 / 4",
    "--media-width": "100cqh",
    "--media-height": "100cqw",
  });
});
