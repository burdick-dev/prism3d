import { afterEach, expect, test } from "bun:test";
import { cleanCameras, mount } from "./fixture";

afterEach(cleanCameras);

test("an allocated still uses the ingress snapshot API rather than opening the live relay", async () => {
  const request = Promise.withResolvers<string>();
  const { camera, screen } = mount({
    setup: (camera) => {
      camera.playback = "snapshot";
    },
    fetch: async (url) => {
      request.resolve(url);
      return new Response(new Blob(["jpeg"], { type: "image/jpeg" }));
    },
  });
  expect(await request.promise).toBe("/ingress/api/printers/atlas/camera/snapshot");
  await screen.findByRole("img", { name: "Snapshot from Atlas" });
  expect(screen.queryByRole("img", { name: "Live camera" })).toBeNull();
  camera.playback = "live";
  await screen.findByRole("img", { name: "Live camera" });
  expect(screen.queryByRole("img", { name: "Snapshot from Atlas" })).toBeNull();
});
