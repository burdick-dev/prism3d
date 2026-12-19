import { expect, test } from "bun:test";
import { requestNative, showInViewport } from "../full-screen";

test("an accepted native fullscreen request needs no fallback", async () => {
  const node = { requestFullscreen: () => Promise.resolve() };
  expect(await requestNative(node)).toBe(true);
});

test("a rejected native fullscreen request leaves fallback available", async () => {
  const node = { requestFullscreen: () => Promise.reject(new TypeError("Fullscreen denied")) };
  expect(await requestNative(node)).toBe(false);
});

function viewportSurface() {
  const attributes = new Map<string, string>();
  return {
    attributes,
    setAttribute(name: string, value: string) {
      attributes.set(name, value);
    },
    removeAttribute(name: string) {
      attributes.delete(name);
    },
  };
}

test("viewport expansion requests a manual popover and cleans up both attributes", () => {
  const surface = viewportSurface();
  let popoverMode: string | undefined;
  const close = showInViewport({
    ...surface,
    showPopover() {
      popoverMode = surface.attributes.get("popover");
    },
  });
  expect(popoverMode).toBe("manual");
  expect(surface.attributes.has("data-camera-fullscreen")).toBe(true);
  close();
  expect(surface.attributes.size).toBe(0);
});

test("a rejected popover leaves only the CSS fullscreen fallback", () => {
  const surface = viewportSurface();
  const close = showInViewport({
    ...surface,
    showPopover() {
      throw new DOMException("Cannot show popover", "InvalidStateError");
    },
  });
  expect([...surface.attributes.keys()]).toEqual(["data-camera-fullscreen"]);
  close();
  expect(surface.attributes.size).toBe(0);
});

test("viewport expansion also supports an element without the Popover API", () => {
  const surface = viewportSurface();
  const close = showInViewport(surface);
  expect([...surface.attributes.keys()]).toEqual(["data-camera-fullscreen"]);
  close();
  expect(surface.attributes.size).toBe(0);
});
