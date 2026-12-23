import { expect, test } from "bun:test";
import { type FrameState, openCameraSocket } from "../camera-browser";
import { playPictures } from "../camera-pictures";
import { playVideo } from "../camera-video";
import { fakeBrowser } from "./camera-browser";

function playback(kind: "pictures" | "video") {
  const { browser, sockets } = fakeBrowser();
  const url = new URL("https://workshop.test/api/printers/fixture/camera/stream");
  const connect = () => openCameraSocket(browser, url);
  const states: (FrameState | "certificate")[] = [];
  const publish = (state: (typeof states)[number]) => states.push(state);
  const failure = (code: string) => (code === "certificate" ? "certificate" : undefined);
  const stop =
    kind === "pictures"
      ? playPictures(document.createElement("img"), { connect, mode: "capped-jpeg" }, publish, browser, failure)
      : playVideo(document.createElement("video"), connect, publish, browser, failure);
  const socket = sockets[0];
  if (!socket) throw new Error("Expected a relay connection");
  return { socket, states, stop };
}

test.each(["pictures", "video"] as const)("the %s decoder reports the caller's relay failure code", (kind) => {
  const { socket, states, stop } = playback(kind);
  socket.receive('{"error":"certificate"}');
  expect(states).toEqual(["certificate"]);
  expect(socket.closed).toBe(true);
  stop();
});

test.each(['{"error":"unknown"}', "{", "null"])(
  "capped JPEG clears a relay that sends %j rather than a frame",
  (text) => {
    const { socket, states, stop } = playback("pictures");
    socket.receive(text);
    expect(states).toEqual(["unreachable"]);
    expect(socket.closed).toBe(true);
    stop();
  },
);
