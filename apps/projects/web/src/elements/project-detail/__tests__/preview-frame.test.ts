import { expect, test } from "bun:test";
import { renderFrame } from "../preview/frame";
import { draw } from "../preview/load";

const front = [0, 0, 0, 10, 0, 0, 10, 0, 10];
const straight = { turn: 0, tilt: 0 };

function frame(points: number[], pose = straight) {
  return renderFrame(new Float32Array(points), pose, 100, 80);
}

test("fits into both axes, keeps proportions and centers a translated model", () => {
  const original = frame(front);
  const moved = frame(front.map((coordinate) => coordinate * 5 - 1000));
  expect(moved).toEqual(original);
  // With a square model in this landscape canvas, the left and right margins are wider.
  const pixel = (x: number, y: number) => original[(y * 100 + x) * 4 + 3];
  expect(pixel(16, 75)).toBeGreaterThan(0);
  expect(pixel(84, 9)).toBeGreaterThan(0);
  expect(pixel(84, 1)).toBe(0);
  expect(pixel(9, 70)).toBe(0);
  expect(pixel(30, 20)).toBe(0);
});

test("the front triangle occludes a sloping face regardless of file order", () => {
  const behind = [0, 2, 0, 10, 6, 0, 10, 2, 10];
  expect(frame([...front, ...behind])).toEqual(frame(front));
  expect(frame([...behind, ...front])).toEqual(frame(front));
  expect(frame(behind)).not.toEqual(frame(front));
});

test("rotation reveals new faces; edge-on geometry has no area", () => {
  const edge = [0, 0, 0, 0, 5, 0, 0, 5, 5];
  expect(frame(edge).some(Boolean)).toBe(false);
  expect(frame(edge, { turn: 90, tilt: 15 }).some(Boolean)).toBe(true);
  expect(frame(front, { turn: 45, tilt: 30 })).not.toEqual(frame(front));
});

test("bounds overdraw even for a mesh made of thousands of overlapping faces", () => {
  const repeated = Array.from({ length: 10_000 }, () => front).flat();
  expect(() => frame(repeated)).toThrow(/too large/i);
});

test("the preview gives the canvas projected pixels and applies the current theme only to the model mask", () => {
  const canvas = document.createElement("canvas");
  canvas.width = 100;
  canvas.height = 80;
  canvas.style.color = "rgb(16, 32, 48)";
  document.body.append(canvas);
  let image: ImageData | undefined;
  let area: number[] | undefined;
  const brush = {
    putImageData: (data: ImageData) => {
      image = data;
    },
    globalCompositeOperation: "source-over" as GlobalCompositeOperation,
    fillStyle: "",
    fillRect: (...bounds: number[]) => {
      area = bounds;
    },
    clearRect: () => {
      throw new Error("Drawing a valid model should not clear the canvas");
    },
  };
  try {
    expect(draw(canvas, new Float32Array(front), straight, brush)).toBe("");
  } finally {
    canvas.remove();
  }
  expect(image && [image.width, image.height]).toEqual([100, 80]);
  expect(image?.data[(75 * 100 + 16) * 4 + 3]).toBeGreaterThan(0);
  expect(image?.data[3]).toBe(0);
  expect(brush.globalCompositeOperation).toBe("source-in");
  expect(brush.fillStyle).toBe("rgb(16, 32, 48)");
  expect(area).toEqual([0, 0, 100, 80]);
});

test("a model beyond the rendering budget clears the old pose instead of displaying stale pixels", () => {
  const canvas = document.createElement("canvas");
  canvas.width = 100;
  canvas.height = 80;
  let cleared: number[] | undefined;
  const brush = {
    putImageData: () => {
      throw new Error("Over-budget pixels must never be drawn");
    },
    globalCompositeOperation: "source-over" as GlobalCompositeOperation,
    fillStyle: "",
    fillRect: () => {
      throw new Error("Over-budget pixels must never be colored");
    },
    clearRect: (...bounds: number[]) => {
      cleared = bounds;
    },
  };
  const repeated = Array.from({ length: 10_000 }, () => front).flat();
  const error = draw(canvas, new Float32Array(repeated), straight, brush);
  expect(error).not.toBe("");
  expect(cleared).toEqual([0, 0, 100, 80]);
});
