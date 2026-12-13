import { describe, expect, test } from "bun:test";
import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import type { Camera } from "../../data/printers";
import { CameraView } from "../camera";

const mjpeg: Camera = { kind: "mjpeg", shown: "http://u1.local/webcam/" };

function view(camera: Camera) {
  return render(<CameraView printerId="1" camera={camera} light={null} />);
}

describe("a camera Prism3D cannot show", () => {
  test.each([
    ["rtsps://u1.local/stream", "Prism3D can't show this kind of camera yet (RTSPS)."],
    ["https://u1.local/live/index.m3u8", "Prism3D can't show this kind of camera yet (HLS)."],
    ["http://u1.local/video.webm", "Prism3D can't show this camera's video format yet."],
  ])("%s says why, with no Try again and no picture", (shown, message) => {
    view({ kind: "unsupported", shown });
    expect(screen.getByRole("alert").textContent).toBe(message);
    expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
    expect(screen.queryByRole("img")).toBeNull();
    expect(screen.getByText("Not shown yet")).toBeTruthy();
  });
});

describe("the feed", () => {
  test("keeps the wheel for zooming instead of scrolling the page", () => {
    const { container } = view(mjpeg);
    const feed = container.querySelector(".camera-feed") as HTMLElement;
    // fireEvent says false when a listener called preventDefault.
    expect(fireEvent.wheel(feed, { deltaY: -100 })).toBe(false);
  });

  test("clears the image's source when it leaves, so the request stops", () => {
    const { unmount } = view(mjpeg);
    const image = screen.getByRole("img", { name: "Live camera" });
    expect(image.getAttribute("src")).toBe("/api/printers/1/camera/mjpeg");
    unmount();
    expect(image.getAttribute("src")).toBeNull();
  });

  test("says when the printer turned the camera away, and Try again starts a new feed", async () => {
    const api = fakeApi({ "GET /api/printers/1/camera/failure": { body: { error: "liveview" } } });
    view(mjpeg);
    fireEvent.error(screen.getByRole("img", { name: "Live camera" }));
    expect((await screen.findByRole("alert")).textContent).toContain("LAN Mode Liveview");
    api.route("GET /api/printers/1/camera/failure", { body: { error: "page" } });
    await userEvent.setup().click(screen.getByRole("button", { name: "Try again" }));
    expect(screen.getByRole("img", { name: "Live camera" })).toBeTruthy();
    expect(screen.getByRole("status").textContent).toBe("Connecting to the camera…");
  });
});
