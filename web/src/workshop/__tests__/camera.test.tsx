import { afterEach, beforeEach, describe, expect, jest, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, fireEvent, render, screen, waitFor, within } from "../../__tests__/as-admin";
import { fakeApi } from "../../__tests__/fake-api";
import { firstItems, nth } from "../../__tests__/items";
import type { PrinterError } from "../data/errors";
import type { Camera, Printer } from "../data/printers";
import { notices } from "../data/requests";
import { WorkshopScreen } from "../screen";
import { coreOneModel, printer, u1Model, x1cModel } from "./fixtures";

const mjpeg: Camera = { kind: "mjpeg", shown: "http://u1.local/webcam/" };
const rtsp: Camera = { kind: "rtsp", shown: "rtsp://192.168.1.20/stream" };
const bambu: Camera = { kind: "rtsp", shown: "rtsps://192.168.19.80:322/streaming/live/1" };
const webrtc: Camera = {
  kind: "webrtc",
  shown: "Chamber",
  orientation: { rotation: 90, flip_horizontal: true, flip_vertical: false, aspect_ratio: "4:3", revision: "a" },
};
const chamber = { ...webrtc, mjpeg_fallback: true };

/** Stands in for the browser's WebSocket, so a test can answer as Prism3D would. */
class FakeSocket {
  static opened: FakeSocket[] = [];
  binaryType = "blob";
  closed = false;
  onmessage: ((event: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor(readonly url: string) {
    FakeSocket.opened.push(this);
  }
  close() {
    this.closed = true;
  }
  say(data: string | ArrayBuffer) {
    act(() => this.onmessage?.({ data }));
  }
}

/** A MediaSource that never opens: enough for the stream to start, without playing video. */
class FakeMediaSource {
  static isTypeSupported() {
    return true;
  }
  addEventListener() {}
}

const scope = globalThis as unknown as Record<string, unknown>;
const saved = { WebSocket: scope["WebSocket"], MediaSource: scope["MediaSource"] };

beforeEach(() => {
  FakeSocket.opened = [];
  scope["WebSocket"] = FakeSocket;
  scope["MediaSource"] = FakeMediaSource;
});

afterEach(() => {
  scope["WebSocket"] = saved.WebSocket;
  scope["MediaSource"] = saved.MediaSource;
});

function workshop(overrides: Partial<Printer>) {
  const api = fakeApi({
    "GET /api/printers": { body: [printer({ name: "U1", ...overrides })] },
    "GET /api/printer-models": { body: [u1Model, x1cModel] },
  });
  render(<WorkshopScreen />);
  return api;
}

async function openCamera() {
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Camera on U1" }));
  return { user, feed: within(screen.getByRole("region", { name: "U1 camera" })) };
}

function limitedCamera(camera: Camera) {
  const api = workshop({ camera });
  api.route("GET /api/printers/camera-preferences", {
    body: {
      profile_scope: "one",
      max_fps: 5,
      live_feeds: "all",
      max_live_feeds: 2,
      snapshot_interval_seconds: 10,
      show_without_camera: true,
    },
  });
}

describe("limited camera playback", () => {
  test("WebRTC waits on the same stream between key frames and falls back only on failure", async () => {
    limitedCamera(chamber);
    const { feed } = await openCamera();
    await waitFor(() => expect(FakeSocket.opened[0]?.url).toBe("ws://localhost/api/printers/1/camera/stream?fps=5"));
    const [stream] = firstItems(FakeSocket.opened, 1);
    const image = feed.getByRole("img", { name: "Live camera" });
    jest.useFakeTimers();
    try {
      stream.say(new ArrayBuffer(10));
      fireEvent.load(image);
      expect(feed.getByText("Live")).toBeTruthy();
      act(() => jest.advanceTimersByTime(12000));
      expect(feed.getByRole("status").textContent).toBe("Waiting for a new frame…");
      expect(feed.queryByText("Live")).toBeNull();
      expect(feed.getByRole("img", { name: "Last camera frame" })).toBe(image);
      expect(feed.getByRole<HTMLButtonElement>("button", { name: "Zoom in" }).disabled).toBe(false);
      expect(feed.queryByRole("alert")).toBeNull();
      expect(feed.queryByRole("button", { name: "Try again" })).toBeNull();
      expect(stream.closed).toBe(false);

      stream.say(new ArrayBuffer(10));
      expect(feed.queryByText("Live")).toBeNull();
      fireEvent.load(image);
      expect(feed.getByRole("img", { name: "Live camera" })).toBe(image);
      expect(feed.getByText("Live")).toBeTruthy();
      expect(feed.queryByRole("status")).toBeNull();
      expect(FakeSocket.opened).toHaveLength(1);

      stream.say(JSON.stringify({ error: "unreachable" }));
      expect(stream.closed).toBe(true);
      expect(feed.getByRole("img", { name: "Live camera" }).getAttribute("src")).toBe(
        "/api/printers/1/camera/mjpeg?fps=5",
      );
    } finally {
      jest.useRealTimers();
    }
  });

  test.each(["tile", "floating"])("RTSP shows the wait without the card's Live badge (%s)", async (view) => {
    limitedCamera(rtsp);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Cameras" }));
    if (view === "floating") await user.click(await screen.findByRole("button", { name: "Float camera, U1" }));
    const image = await screen.findByRole("img", { name: "Live camera" });
    const stream = nth(FakeSocket.opened, FakeSocket.opened.length - 1);
    jest.useFakeTimers();
    try {
      stream.say(new ArrayBuffer(10));
      fireEvent.load(image);
      act(() => jest.advanceTimersByTime(12000));
      expect(screen.getByText("Waiting for a new frame…")).toBeTruthy();
      expect(screen.queryByRole("img", { name: "Live camera" })).toBeNull();
      act(() => stream.onclose?.());
      expect(screen.getByRole("alert").getAttribute("data-state")).toBe("unreachable");
      expect(screen.queryByText("Waiting for a new frame…")).toBeNull();
    } finally {
      jest.useRealTimers();
    }
  });
});

describe("the camera button", () => {
  test("shows on a reachable printer with a camera, and not on one without or one offline", async () => {
    workshop({ camera: null });
    await screen.findByRole("button", { name: "Actions for U1" });
    expect(screen.queryByRole("button", { name: "Camera on U1" })).toBeNull();
  });

  test("is not offered while the printer cannot be reached", async () => {
    workshop({ camera: mjpeg, status: "unavailable" });
    await screen.findAllByText("Trying to reconnect");
    expect(screen.queryByRole("button", { name: "Camera on U1" })).toBeNull();
  });

  test("shows the feed in the card while pressed, and hides it when pressed again", async () => {
    workshop({ camera: mjpeg });
    const { user, feed } = await openCamera();
    const button = screen.getByRole("button", { name: "Camera on U1" });
    expect(button.getAttribute("aria-pressed")).toBe("true");
    expect(feed.getByRole("status").textContent).toBe("Connecting to the camera…");
    const image = feed.getByRole("img", { name: "Live camera" });
    expect(image.getAttribute("src")).toBe("/api/printers/1/camera/mjpeg");
    expect(screen.queryByRole("button", { name: /close/i })).toBeNull();
    await user.click(button);
    expect(screen.queryByRole("region", { name: "U1 camera" })).toBeNull();
    expect(button.getAttribute("aria-pressed")).toBe("false");
    // Without its source, the browser stops the request, so Prism3D sees the viewer leave.
    expect(image.getAttribute("src")).toBeNull();
  });

  test("a message about the camera marks the button and shows under the feed", async () => {
    const monitoringOff: PrinterError = {
      message: "monitor.unavailable",
      category: "monitor",
      level: "info",
      place: "camera",
      title: "Print monitoring is off",
      detail: "A camera or sensor isn't working, so the printer can't watch this print.",
    };
    workshop({ camera: mjpeg, errors: [monitoringOff] });
    expect(await screen.findByText("Info: Print monitoring is off")).toBeTruthy();
    const { feed } = await openCamera();
    expect(feed.getByRole("region", { name: "Print monitoring is off" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /notices? from the printer/ })).toBeNull();
  });
});

describe("the camera feed", () => {
  test("an MJPEG camera shows as live once its first frame is in", async () => {
    workshop({ camera: mjpeg });
    const { feed } = await openCamera();
    fireEvent.load(feed.getByRole("img", { name: "Live camera" }));
    expect(feed.getByText("Live")).toBeTruthy();
    expect(feed.queryByRole("status")).toBeNull();
    expect(feed.getByText("MJPEG · through Prism3D")).toBeTruthy();
  });

  test("a camera that cannot be reached says so, and Try again asks again", async () => {
    workshop({ camera: mjpeg });
    const { user, feed } = await openCamera();
    fireEvent.error(feed.getByRole("img", { name: "Live camera" }));
    expect((await feed.findByRole("alert")).getAttribute("data-state")).toBe("unreachable");
    expect(feed.queryByRole("img")).toBeNull();
    await user.click(feed.getByRole("button", { name: "Try again" }));
    expect(feed.getByRole("img", { name: "Live camera" })).toBeTruthy();
    expect(feed.getByRole("status").textContent).toBe("Connecting to the camera…");
  });

  test("an RTSP camera is watched through Prism3D, and hiding the feed stops it", async () => {
    workshop({ camera: rtsp });
    const { user, feed } = await openCamera();
    expect(FakeSocket.opened.map((socket) => socket.url)).toEqual(["ws://localhost/api/printers/1/camera/stream"]);
    expect(feed.getByText("RTSP · through Prism3D · about a second behind")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Camera on U1" }));
    expect(nth(FakeSocket.opened, 0).closed).toBe(true);
  });

  test("an RTSP camera Prism3D cannot reach says so", async () => {
    workshop({ camera: rtsp });
    const { feed } = await openCamera();
    nth(FakeSocket.opened, 0).say(JSON.stringify({ error: "unreachable" }));
    await waitFor(() => expect(feed.getByRole("alert").getAttribute("data-state")).toBe("unreachable"));
  });

  test("an RTSP camera whose video Prism3D cannot pass on says so", async () => {
    workshop({ camera: rtsp });
    const { feed } = await openCamera();
    nth(FakeSocket.opened, 0).say(JSON.stringify({ error: "unsupported" }));
    await waitFor(() =>
      expect(feed.getByRole("alert").textContent).toBe("Prism3D can't show this camera's video format yet."),
    );
  });

  test("a kind of camera Prism3D cannot show yet says which, without connecting", async () => {
    workshop({ camera: { kind: "unsupported", shown: "https://u1.local/live/index.m3u8" } });
    const { feed } = await openCamera();
    expect(feed.getByRole("alert").textContent).toBe("Prism3D can't show this kind of camera yet (HLS).");
    expect(FakeSocket.opened).toEqual([]);
    expect(feed.queryByRole("button", { name: "Try again" })).toBeNull();
  });
});

describe("Moonraker WebRTC playback", () => {
  test("plays through Prism3D on demand and releases the relay when the card closes", async () => {
    workshop({ camera: chamber });
    await screen.findByRole("button", { name: "Camera on U1" });
    expect(FakeSocket.opened).toEqual([]);
    const { user, feed } = await openCamera();
    const [stream] = firstItems(FakeSocket.opened, 1);
    expect(stream.url).toBe("ws://localhost/api/printers/1/camera/stream");
    const video = feed.getByLabelText("Live camera");
    fireEvent.playing(video);
    expect(feed.getByText("Live")).toBeTruthy();
    expect(feed.getByText("WebRTC · through Prism3D")).toBeTruthy();
    expect(feed.queryByRole("img", { name: "Live camera" })).toBeNull();
    expect(stream.closed).toBe(false);
    await user.click(screen.getByRole("button", { name: "Camera on U1" }));
    expect(stream.closed).toBe(true);
    expect(video.isConnected).toBe(false);
  });

  test("a failed relay switches only the media, keeping zoom, orientation and controls until closed", async () => {
    workshop({ id: "chamber 2", camera: chamber });
    const { user, feed } = await openCamera();
    const zoom = feed.getByRole("button", { name: "Zoom in" });
    await user.click(zoom);
    const video = feed.getByLabelText("Live camera");
    fireEvent.playing(video);
    const [stream] = firstItems(FakeSocket.opened, 1);
    stream.say(JSON.stringify({ error: "unsupported" }));
    expect(stream.closed).toBe(true);
    expect(video.isConnected).toBe(false);
    expect(feed.queryByText("Live")).toBeNull();
    expect(feed.getByRole("status").textContent).toBe("Connecting to the camera…");
    const picture = feed.getByRole("img", { name: "Live camera" });
    expect(picture.getAttribute("src")).toBe("/api/printers/chamber%202/camera/mjpeg");
    expect(picture.style.transform).toBe("translate(0px, 0px) scale(1.25) var(--camera-transform)");
    expect(feed.getByRole("button", { name: "Zoom in" })).toBe(zoom);
    fireEvent.load(picture);
    expect(feed.getByText("Live")).toBeTruthy();
    expect(feed.getByText("MJPEG · through Prism3D")).toBeTruthy();
    expect(feed.queryByText(/WebRTC/)).toBeNull();
    await user.click(screen.getByRole("button", { name: "Camera on U1" }));
    expect(picture.getAttribute("src")).toBeNull();
  });

  test("a decode error uses the fallback once; if that fails, Retry starts with WebRTC", async () => {
    const api = workshop({ camera: chamber });
    api.route("GET /api/printers/1/camera/failure", { status: 204 });
    const { user, feed } = await openCamera();
    fireEvent.error(feed.getByLabelText("Live camera"));
    const picture = feed.getByRole("img", { name: "Live camera" });
    fireEvent.error(picture);
    expect((await feed.findByRole("alert")).getAttribute("data-state")).toBe("unreachable");
    await user.click(feed.getByRole("button", { name: "Try again" }));
    expect(picture.getAttribute("src")).toBeNull();
    expect(feed.getByText("WebRTC · through Prism3D")).toBeTruthy();
    expect(nth(FakeSocket.opened, 1).url).toBe("ws://localhost/api/printers/1/camera/stream");
    fireEvent.playing(feed.getByLabelText("Live camera"));
    expect(feed.getByText("Live")).toBeTruthy();
    expect(feed.queryByRole("alert")).toBeNull();
  });

  test("without a fallback a dropped connection offers Retry, not an image", async () => {
    workshop({ camera: webrtc });
    const { user, feed } = await openCamera();
    act(() => nth(FakeSocket.opened, 0).onclose?.());
    expect(feed.getByRole("alert").getAttribute("data-state")).toBe("unreachable");
    expect(feed.queryByRole("img", { name: "Live camera" })).toBeNull();
    await user.click(feed.getByRole("button", { name: "Try again" }));
    fireEvent.playing(feed.getByLabelText("Live camera"));
    expect(feed.getByText("Live")).toBeTruthy();
    expect(feed.getByText("WebRTC · through Prism3D")).toBeTruthy();
  });
});

describe("why an MJPEG camera failed", () => {
  test("an MJPEG address that is a web page says so, and asks for the stream's address", async () => {
    const api = workshop({ camera: mjpeg });
    api.route("GET /api/printers/1/camera/failure", { body: { error: "page" } });
    const { feed } = await openCamera();
    fireEvent.error(feed.getByRole("img", { name: "Live camera" }));
    expect((await feed.findByRole("alert")).textContent).toBe(
      "That address is a web page, not a camera stream. Edit the printer and enter the camera's stream address.",
    );
    expect(feed.queryByRole("button", { name: "Try again" })).toBeNull();
  });

  test("a failed image offers Try again while Prism3D has not said why", async () => {
    const api = workshop({ camera: mjpeg });
    api.route("GET /api/printers/1/camera/failure", () => new Promise(() => {}));
    const { feed } = await openCamera();
    fireEvent.error(feed.getByRole("img", { name: "Live camera" }));
    expect((await feed.findByRole("alert")).getAttribute("data-state")).toBe("unreachable");
    expect(feed.getByRole("button", { name: "Try again" })).toBeTruthy();
  });

  test("why the last camera failed does not reach a camera saved since", async () => {
    // The list is read again every two seconds, so the clock is the test's from the start.
    jest.useFakeTimers();
    try {
      const api = workshop({ camera: mjpeg });
      let answer: (reply: { body: unknown }) => void = () => {};
      api.route("GET /api/printers/1/camera/failure", () => new Promise((resolve) => (answer = resolve)));
      const user = userEvent.setup({ advanceTimers: jest.advanceTimersByTime });
      await act(async () => {});
      await user.click(screen.getByRole("button", { name: "Camera on U1" }));
      const feed = within(screen.getByRole("region", { name: "U1 camera" }));
      fireEvent.error(feed.getByRole("img", { name: "Live camera" }));
      api.route("GET /api/printers", { body: [printer({ name: "U1", camera: rtsp })] });
      await act(async () => jest.advanceTimersByTime(2000));
      expect(feed.getByText("RTSP · through Prism3D · about a second behind")).toBeTruthy();
      await act(async () => answer({ body: { error: "page" } }));
      expect(feed.getByRole("status").textContent).toBe("Connecting to the camera…");
      expect(feed.queryByRole("alert")).toBeNull();
    } finally {
      jest.useRealTimers();
    }
  });

  test("an MJPEG camera whose answer Prism3D cannot read says so", async () => {
    const api = workshop({ camera: mjpeg });
    api.route("GET /api/printers/1/camera/failure", { body: { error: "unsupported" } });
    const { feed } = await openCamera();
    fireEvent.error(feed.getByRole("img", { name: "Live camera" }));
    expect((await feed.findByRole("alert")).textContent).toBe("Prism3D can't show this camera's video format yet.");
  });
});

describe("a Bambu printer's camera", () => {
  test("an RTSPS certificate failure asks the operator to verify the printer's identity", async () => {
    workshop({ camera: bambu });
    const { feed } = await openCamera();
    nth(FakeSocket.opened, 0).say(JSON.stringify({ error: "certificate" }));
    expect((await feed.findByRole("alert")).getAttribute("data-state")).toBe("certificate");
  });

  test("turned away by the printer, asks for LAN Mode Liveview, and Try again asks again", async () => {
    workshop({ camera: bambu });
    const { user, feed } = await openCamera();
    nth(FakeSocket.opened, 0).say(JSON.stringify({ error: "liveview" }));
    expect((await feed.findByRole("alert")).getAttribute("data-state")).toBe("liveview");
    await user.click(feed.getByRole("button", { name: "Try again" }));
    expect(feed.queryByRole("alert")).toBeNull();
    expect(FakeSocket.opened).toHaveLength(2);
  });
});

async function edit(overrides: Partial<Printer>, answer: { status: number; body?: unknown } = { status: 204 }) {
  const api = workshop(overrides);
  api.route("POST /api/printers/1", answer);
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Actions for U1" }));
  await user.click(screen.getByRole("button", { name: "Edit printer" }));
  return { api, user };
}

describe("a printer's camera address", () => {
  test("is entered on the edit form and sent with the printer", async () => {
    const { api, user } = await edit({ camera: null });
    await user.click(screen.getByRole("radio", { name: "Custom URL" }));
    await user.type(screen.getByLabelText("Camera URL"), "rtsp://maker:pw@192.168.1.20/stream");
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(nth(api.sent("POST", "/api/printers/1"), 0).body).toMatchObject({
      camera: "rtsp://maker:pw@192.168.1.20/stream",
    });
  });

  test("PrusaLink explains the Buddy3D camera's separate address and workshop visibility", async () => {
    const address = "printer.example";
    const { api, user } = await edit({ model: coreOneModel, address, camera: null });
    const url = "rtsp://camera.example/live";
    const camera = within(screen.getByRole("group", { name: "Camera" }));
    // The save cannot prove that the operator was told this is a shared feed.
    expect(camera.getByText(/For Buddy3D/).textContent).toContain("shared with the workshop");
    expect(camera.getByRole("radio", { name: "Camera URL" })).toHaveProperty("checked", true);
    const field = camera.getByRole<HTMLInputElement>("textbox", { name: "Camera URL (optional)" });
    expect(field.value).toBe("");
    await user.type(field, url);
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("heading", { name: "Printers" });
    const body = nth(api.sent("POST", "/api/printers/1"), 0).body;
    expect(body).toMatchObject({ address, camera: url });
    expect(body).not.toHaveProperty("camera_source");
  });

  test("once saved, shows without its password, is kept when left empty, and can be forgotten", async () => {
    const { api, user } = await edit({ camera: rtsp });
    const field = screen.getByLabelText("Camera URL (optional)") as HTMLInputElement;
    expect(field.value).toBe("");
    expect(field.placeholder).toBe(rtsp.shown);
    await user.click(screen.getByRole("button", { name: "Forget the saved camera" }));
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(nth(api.sent("POST", "/api/printers/1"), 0).body).toMatchObject({ camera: "", forget_camera: true });
  });

  test("that Prism3D cannot open is refused on the form", async () => {
    const { user } = await edit({ camera: null }, { status: 422, body: { error: "camera" } });
    await user.click(screen.getByRole("radio", { name: "Custom URL" }));
    await user.type(screen.getByLabelText("Camera URL"), "ftp://camera.local/live");
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect((await screen.findByRole("alert")).textContent).toBe(notices.badCamera);
  });

  test("a built-in Bambu camera can use a separate still but isn't a saved custom address", async () => {
    const { api, user } = await edit({ camera: bambu, model: x1cModel, serial: "01S00A000000000" });
    expect(screen.getByLabelText("Camera URL (optional)").getAttribute("placeholder")).not.toBe(bambu.shown);
    expect(screen.queryByText("Forget the saved camera")).toBeNull();
    await user.type(screen.getByLabelText("Snapshot URL (optional)"), "https://camera.example/still");
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("heading", { name: "Printers" });
    const body = nth(api.sent("POST", "/api/printers/1"), 0).body;
    expect(body).toMatchObject({ snapshot_url: "https://camera.example/still" });
    expect(body).not.toHaveProperty("bambu_controls");
    expect(body).not.toHaveProperty("camera_source");
  });
});

describe("Moonraker camera selection", () => {
  const cameras = [
    { uid: "front", name: "Chamber", service: "webrtc-camerastreamer", enabled: true, kind: "mjpeg" },
    { uid: "top", name: "Overhead", service: "rtsp", enabled: true, kind: "rtsp" },
    { uid: "off", name: "Side", service: "mjpegstreamer", enabled: false, kind: null },
    { uid: "other", name: "Rear", service: "webrtc", enabled: true, kind: null },
    { uid: "still", name: "Plate", service: "snapshot", enabled: true, kind: null },
  ] as const;

  test("rotation and flips are applied to the selected camera without changing its address", async () => {
    const orientation = {
      rotation: 90,
      flip_horizontal: true,
      flip_vertical: false,
      aspect_ratio: "4:3",
      revision: "a",
    } as const;
    workshop({ camera: { ...mjpeg, orientation } });
    const { feed } = await openCamera();
    const media = feed.getByRole("img", { name: "Live camera" });
    expect(media.style.transform).toBe("translate(0px, 0px) scale(1) var(--camera-transform)");
    expect(media.getAttribute("src")).toBe("/api/printers/1/camera/mjpeg");
  });

  test("an unrelated edit does not reassert a stale camera selection", async () => {
    const { api, user } = await edit({
      camera: mjpeg,
      camera_choices: { source: "uid:front", automatic: "front", cameras },
    });
    await user.type(screen.getByLabelText("Printer name"), " renamed");
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("heading", { name: "Printers" });
    const body = nth(api.sent("POST", "/api/printers/1"), 0).body;
    for (const field of ["camera_source", "initial_camera_source", "camera_uid"])
      expect(body).not.toHaveProperty(field);
  });

  test("previews only on request, then pins another camera without submitting an address", async () => {
    const { api, user } = await edit({
      camera: mjpeg,
      camera_choices: { source: "automatic", automatic: "front", cameras },
    });
    expect(screen.getByText(/Anyone in this workshop/)).toBeTruthy();
    expect(screen.getByText(/Using its MJPEG/)).toBeTruthy();
    expect(screen.getByText("No supported local stream")).toBeTruthy();
    expect(screen.getByText(/Snapshots only/)).toBeTruthy();
    expect(screen.queryByRole("img", { name: "Live camera" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Show preview" }));
    expect(screen.getByRole("img", { name: "Live camera" })).toBeTruthy();
    await user.click(screen.getByRole("radio", { name: "A specific camera" }));
    expect(screen.getByRole<HTMLInputElement>("radio", { name: "Side" }).disabled).toBe(true);
    expect(screen.getByRole<HTMLInputElement>("radio", { name: "Rear" }).disabled).toBe(true);
    await user.click(screen.getByRole("radio", { name: "Overhead" }));
    expect(screen.queryByRole("img", { name: "Live camera" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("heading", { name: "Printers" });
    const body = nth(api.sent("POST", "/api/printers/1"), 0).body;
    expect(body).toMatchObject({ camera_source: "uid:top" });
    expect(body).not.toHaveProperty("camera");
  });

  test("labels playable WebRTC choices and previews only the saved feed, including its fallback", async () => {
    const front = { ...cameras[0], kind: "webrtc", mjpeg_fallback: true } as const;
    const rear = { ...cameras[3], kind: "webrtc" } as const;
    const { api, user } = await edit({
      camera: chamber,
      camera_choices: { source: "automatic", automatic: "front", cameras: [front, rear] },
    });
    expect(screen.getByText("Live video · WebRTC · MJPEG fallback · In use")).toBeTruthy();
    expect(screen.getByText("Live video · WebRTC")).toBeTruthy();
    expect(FakeSocket.opened).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Show preview" }));
    nth(FakeSocket.opened, 0).say(JSON.stringify({ error: "unreachable" }));
    const picture = screen.getByRole("img", { name: "Live camera" });
    expect(screen.getByText("MJPEG · through Prism3D")).toBeTruthy();
    await user.click(screen.getByRole("radio", { name: "A specific camera" }));
    expect(picture.getAttribute("src")).toBeNull();
    await user.click(screen.getByRole("radio", { name: "Rear" }));
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("heading", { name: "Printers" });
    const body = nth(api.sent("POST", "/api/printers/1"), 0).body;
    expect(body).toMatchObject({ camera_source: "uid:other" });
    expect(body).not.toHaveProperty("camera");
  });

  test("a missing selection stays unavailable until changed; disabled never offers a preview", async () => {
    const { api, user } = await edit({
      camera: null,
      camera_choices: { source: "uid:gone", automatic: "front", cameras },
    });
    expect(screen.getByRole<HTMLInputElement>("radio", { name: "A specific camera" }).checked).toBe(true);
    expect(screen.getByText(/no longer listed/i)).toBeTruthy();
    expect(screen.queryByText("Show preview")).toBeNull();
    await user.click(screen.getByRole("radio", { name: "Disabled" }));
    expect(screen.queryByText(/Anyone in this workshop/)).toBeNull();
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(nth(api.sent("POST", "/api/printers/1"), 0).body).toMatchObject({ camera_source: "disabled" });
  });
});
