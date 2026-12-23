import { expect, test } from "bun:test";
import { path, vase, visit } from "./fixture";

function visibility(browser: Window) {
  const Native = browser.document.defaultView?.IntersectionObserver;
  if (!Native) throw new Error("Expected IntersectionObserver in the test browser");
  const watched = new Set<Element>();
  let deliver: ((entry: IntersectionObserverEntry) => void) | undefined;
  class TestObserver extends Native {
    constructor(callback: IntersectionObserverCallback) {
      super(callback);
      deliver = (entry) => callback([entry], this);
    }

    override observe(target: Element) {
      watched.add(target);
    }

    override unobserve(target: Element) {
      watched.delete(target);
    }

    override disconnect() {
      watched.clear();
    }
  }
  Object.defineProperty(browser, "IntersectionObserver", { configurable: true, value: TestObserver });
  return {
    watched,
    notify(target: Element, isIntersecting: boolean) {
      const bounds = target.getBoundingClientRect();
      deliver?.({
        target,
        boundingClientRect: bounds,
        intersectionRect: bounds,
        rootBounds: null,
        time: 0,
        intersectionRatio: isIntersecting ? 1 : 0,
        isIntersecting,
      });
    },
  };
}

test("a gallery thumbnail requests media only in view and releases it when filtered out or disconnected", async () => {
  const view = visit([vase]);
  const viewport = visibility(view.browser);
  const watch = await view.screen.findByRole("button", { name: `Watch ${vase.name}` });
  const video = [...viewport.watched].find((target) => watch.contains(target));
  if (!(video instanceof HTMLVideoElement)) throw new Error("Expected to observe the thumbnail video");
  expect(video.hasAttribute("src")).toBe(false);
  viewport.notify(video, true);
  expect(video.getAttribute("src")).toBe(`${path}/vase/video?revision=original%2F1%2B2%3D#t=0.001`);
  viewport.notify(video, false);
  expect(video.hasAttribute("src")).toBe(false);
  viewport.notify(video, true);
  await view.click("Bench");
  expect(viewport.watched.size).toBe(0);
  expect(video.hasAttribute("src")).toBe(false);
  await view.click("All printers");
  const returned = [...viewport.watched][0];
  if (!returned) throw new Error("Expected the returned thumbnail to be observed");
  viewport.notify(returned, true);
  expect(returned.hasAttribute("src")).toBe(true);
  view.element.remove();
  expect(viewport.watched.size).toBe(0);
  expect(returned.hasAttribute("src")).toBe(false);
  viewport.notify(returned, true);
  expect(returned.hasAttribute("src")).toBe(false);
});
