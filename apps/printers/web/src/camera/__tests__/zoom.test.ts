import { expect, test } from "bun:test";
import { fireEvent } from "@testing-library/dom";
import { CameraZoom } from "../zoom";

function gestures() {
  const zoom = new CameraZoom(() => {});
  const image = document.createElement("img");
  image.addEventListener("pointerdown", zoom.start);
  image.addEventListener("pointermove", zoom.move);
  image.addEventListener("lostpointercapture", zoom.stop);
  image.addEventListener("pointerup", zoom.stop);
  return { zoom, image };
}

test("two contact points pinch to zoom and the remaining pointer pans the enlarged frame", () => {
  const { zoom, image } = gestures();
  fireEvent.pointerDown(image, { pointerId: 1, clientX: 0, clientY: 0 });
  fireEvent.pointerDown(image, { pointerId: 2, clientX: 40, clientY: 0 });
  fireEvent.pointerMove(image, { pointerId: 2, clientX: 80, clientY: 0 });
  expect(zoom.percent).toBe(200);
  fireEvent.pointerUp(image, { pointerId: 2 });
  fireEvent.pointerMove(image, { pointerId: 1, clientX: 12, clientY: -5 });
  expect(zoom.transform).toBe("translate(12px, -5px) scale(2)");
  fireEvent.lostPointerCapture(image, { pointerId: 1 });
  fireEvent.pointerMove(image, { pointerId: 1, clientX: 30, clientY: 70 });
  expect(zoom.transform).toBe("translate(12px, -5px) scale(2)");
});

test("returning to 100% centers a previously panned feed", () => {
  const { zoom, image } = gestures();
  zoom.zoomIn();
  fireEvent.pointerDown(image, { pointerId: 1, clientX: 0, clientY: 0 });
  fireEvent.pointerMove(image, { pointerId: 1, clientX: 50, clientY: 0 });
  expect(zoom.transform).toBe("translate(50px, 0px) scale(1.25)");
  zoom.zoomOut();
  expect(zoom.canZoomOut).toBe(false);
  expect(zoom.transform).toBe("translate(0px, 0px) scale(1)");
});
