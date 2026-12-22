import { expect, jest, test } from "bun:test";
import { act, render, screen } from "@testing-library/react";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { playOverlay } from "../media";
import { OverlaySource, readShared } from "../source";

function hash(fragment: string) {
  window.history.replaceState(null, "", `/overlay?fps=2#${fragment}`);
  window.dispatchEvent(new Event("hashchange"));
}

async function poll() {
  await act(async () => jest.advanceTimersByTime(2000));
}

test("a link uses only its fragment, recovers after discovery loss, and clears on denial", async () => {
  jest.useFakeTimers();
  try {
    const api = fakeApi({
      "GET /api/overlay": (_request, init) => {
        expect(init?.credentials).toBe("omit");
        expect(init?.redirect).toBe("error");
        return { body: { data: { name: "Atlas" } } };
      },
    });
    hash("");
    render(<OverlaySource />);
    const reads = () => api.sent("GET", "/api/overlay");
    expect(reads()).toHaveLength(0);
    await act(async () => hash("first"));
    expect(screen.getByText("Atlas")).toBeTruthy();
    expect(nth(reads(), 0).headers.get("Authorization")).toBe("Bearer first");
    expect(nth(reads(), 0).query).toBe("");
    api.route("GET /api/overlay", { status: 503 });
    await poll();
    expect(screen.queryByText("Atlas")).toBeNull();
    api.route("GET /api/overlay", { body: { data: { name: "Atlas" } } });
    await poll();
    expect(screen.getByText("Atlas")).toBeTruthy();
    api.route("GET /api/overlay", { status: 401 });
    await poll();
    expect(screen.queryByText("Atlas")).toBeNull();
    await poll();
    expect(reads()).toHaveLength(4);
    expect(api.sent("GET", "/api/printers")).toHaveLength(0);
    expect(api.navigations()).toEqual([]);
  } finally {
    jest.useRealTimers();
  }
});

test("a stalled overlay read is aborted before retrying", async () => {
  jest.useFakeTimers();
  try {
    const request = new AbortController();
    fakeApi({ "GET /api/overlay": () => new Promise(() => {}) });
    const result = readShared("first", request);
    jest.advanceTimersByTime(5000);
    expect(await result).toEqual({ next: null, denied: false });
    expect(request.signal.aborted).toBe(true);
  } finally {
    jest.useRealTimers();
  }
});

class Socket {
  sent: string[] = [];
  closed = false;
  onopen?: () => void;
  onclose?: () => void;
  constructor(readonly url: string) {}
  send(text: string) {
    this.sent.push(text);
  }
  close() {
    this.closed = true;
  }
}

test("overlay playback sends the token after upgrade and releases each failed socket", () => {
  jest.useFakeTimers();
  try {
    const sockets: Socket[] = [];
    const stop = playOverlay(
      document.createElement("div"),
      { token: "sample", fps: 2, camera: { kind: "usb" } },
      (url) => {
        const socket = new Socket(url);
        sockets.push(socket);
        if (sockets.length === 2) throw new Error("blocked");
        return socket as unknown as WebSocket;
      },
    );
    const first = nth(sockets, 0);
    expect(first.url).toEndWith("/api/overlay/stream?fps=2");
    expect(first.sent).toEqual([]);
    first.onopen?.();
    expect(first.sent).toEqual(["sample"]);
    first.onclose?.();
    jest.advanceTimersByTime(6000);
    expect(first.closed).toBe(true);
    expect(nth(sockets, 2).url).toBe(first.url);
    stop();
    expect(nth(sockets, 2).closed).toBe(true);
  } finally {
    jest.useRealTimers();
  }
});

test("without MediaSource the WebRTC fallback uses the granted overlay socket, not the fleet", async () => {
  const opened = Promise.withResolvers<string>();
  const camera = { kind: "webrtc" as const, mjpeg_fallback: true };
  const stop = playOverlay(document.createElement("div"), { token: "sample", fps: 0, camera }, (url) => {
    opened.resolve(url);
    return new Socket(url) as unknown as WebSocket;
  });
  try {
    expect(await opened.promise).toEndWith("/api/overlay/stream?fallback=true");
  } finally {
    stop();
  }
});

test("a browser without a video decoder can still display the granted status", async () => {
  window.history.replaceState(null, "", "/overlay?fps=0#first");
  fakeApi({ "GET /api/overlay": { body: { data: { status: "Paused" }, camera: { kind: "rtsp" } } } });
  render(<OverlaySource />);
  expect(await screen.findByText("Paused")).toBeTruthy();
  expect(screen.queryByLabelText("Camera")).toBeNull();
});
