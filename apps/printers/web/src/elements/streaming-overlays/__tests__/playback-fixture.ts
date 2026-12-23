import { within } from "@testing-library/dom";
import { fakeBrowser, type Options } from "../../../overlay/__tests__/camera-browser";
import type { FrameState } from "../../../overlay/camera-browser";
import type { Camera, OverlayPrinter } from "../../../settings/overlay-api";
import { playCamera } from "../camera-preview";

export { codecHello, setBuffered, videoMime } from "../../../overlay/__tests__/camera-browser";

export function preview(options: Options = {}) {
  // A detached surface; happy-dom does not load images and the media events are supplied by the tests.
  const host = document.createElement("div");
  const states: FrameState[] = [];
  const fake = fakeBrowser(options);
  const screen = within(host);
  return {
    ...fake,
    host,
    states,
    start(camera: Camera | null, fps = 0, rotation?: number) {
      const printer: OverlayPrinter = {
        camera,
        ...(rotation === undefined ? {} : { camera_rotation: rotation }),
        id: "a/b #1",
        name: "Fixture printer",
        model: { name: "Fixture model" },
      };
      return playCamera(
        host,
        printer,
        "https://workshop.test/ingress/printers/",
        fps,
        (state) => states.push(state),
        fake.browser,
      );
    },
    image() {
      return screen.getByRole<HTMLImageElement>("img", { name: "Live camera" });
    },
    video() {
      return screen.getByLabelText<HTMLVideoElement>("Live camera");
    },
    socket() {
      const socket = fake.sockets.at(-1);
      if (!socket) throw new Error("Expected a camera socket");
      return socket;
    },
    source() {
      const source = fake.media.at(-1);
      if (!source) throw new Error("Expected a camera MediaSource");
      return source;
    },
  };
}
