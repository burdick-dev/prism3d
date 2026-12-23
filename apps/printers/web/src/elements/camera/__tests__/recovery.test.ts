import { afterEach, expect, test } from "bun:test";
import { waitFor } from "@testing-library/dom";
import { cleanCameras, mount } from "./fixture";

afterEach(cleanCameras);

test("pagehide releases a camera request and pageshow starts a new one", async () => {
  const { camera, screen, doc } = mount();
  const original = await screen.findByRole("img", { name: "Live camera" });
  const view = doc.defaultView;
  if (!view) throw new Error("Expected a camera document window");
  view.dispatchEvent(new Event("pagehide"));
  await camera.updateComplete;
  expect(original.hasAttribute("src")).toBe(false);
  expect(screen.queryByRole("img", { name: "Live camera" })).toBeNull();
  view.dispatchEvent(new Event("pageshow"));
  expect(await screen.findByRole("img", { name: "Live camera" })).not.toBe(original);
});

test("a floating camera stops when the viewport becomes a phone", async () => {
  const { camera, screen, setViewport } = mount({
    setup: (element) => {
      element.presentation = "floating";
    },
  });
  const original = await screen.findByRole("img", { name: "Live camera" });
  setViewport({ width: 390 });
  await camera.updateComplete;
  expect(original.hasAttribute("src")).toBe(false);
  expect(screen.queryByRole("region", { name: "Atlas camera" })).toBeNull();
});

test("floating a tile closes its original live relay without removing the return action", async () => {
  const { camera, screen } = mount({
    setup: (element) => {
      element.presentation = "tile";
    },
  });
  const original = await screen.findByRole("img", { name: "Live camera" });
  camera.playback = "floating";
  await camera.updateComplete;
  expect(original.hasAttribute("src")).toBe(false);
  expect(screen.getByRole("status").getAttribute("data-state")).toBe("floating");
  expect(screen.getByRole("button", { name: "Return floating camera, Atlas", pressed: true })).not.toBeNull();
});

test("a failed first snapshot replaces loading with an unavailable state", async () => {
  const answer = Promise.withResolvers<Response>();
  const { screen } = mount({
    setup: (element) => {
      element.playback = "snapshot";
    },
    fetch: () => answer.promise,
  });
  const pending = await screen.findByRole("status");
  expect(pending.getAttribute("data-state")).toBe("loading");
  answer.reject(new Error("Fixture read unavailable"));
  await waitFor(() => expect(screen.getByRole("status").getAttribute("data-state")).toBe("unavailable"));
  expect(screen.queryByRole("img", { name: "Snapshot from Atlas" })).toBeNull();
});
