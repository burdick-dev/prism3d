import { expect, test } from "bun:test";
import { requestNative, showInViewport } from "../full-screen";

test("an accepted native fullscreen request needs no fallback", async () => {
  expect(await requestNative({ requestFullscreen: async () => {} })).toBe(true);
});

test("a rejected native request leaves fullscreen fallback available", async () => {
  const node = {
    requestFullscreen: async () => {
      throw new TypeError("Fullscreen denied");
    },
  };
  expect(await requestNative(node)).toBe(false);
});

function surface() {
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

test("viewport expansion opens a manual popover and clears both attributes when closed", () => {
  const node = surface();
  let popoverMode: string | undefined;
  const close = showInViewport({
    ...node,
    showPopover() {
      popoverMode = node.attributes.get("popover");
    },
  });
  expect(popoverMode).toBe("manual");
  expect(node.attributes.has("data-camera-fullscreen")).toBe(true);
  close();
  expect(node.attributes.size).toBe(0);
});

test.each([
  ["absent", undefined],
  [
    "refused",
    () => {
      throw new DOMException("Cannot show popover", "InvalidStateError");
    },
  ],
] as const)("an %s popover leaves the CSS fullscreen fallback", (_mode, showPopover) => {
  const node = surface();
  const close = showInViewport(showPopover ? { ...node, showPopover } : node);
  expect([...node.attributes.keys()]).toEqual(["data-camera-fullscreen"]);
  close();
  expect(node.attributes.size).toBe(0);
});
