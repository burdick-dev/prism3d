import type { Area, Point } from "./model";

export const initialArea: Area = [
  [0.2, 0.3],
  [0.8, 0.3],
  [0.9, 0.83],
  [0.1, 0.83],
];

/** The displayed image has Y increasing downwards, so clockwise turns have a positive cross product. */
export function validArea(area: Area) {
  return area.every(([x, y], index) => {
    const [bx, by] = area[(index + 1) % 4] ?? [x, y];
    const [cx, cy] = area[(index + 2) % 4] ?? [x, y];
    return (bx - x) * (cy - y) - (by - y) * (cx - x) >= 0.01;
  });
}

export function areaChanged(area: Area, saved: Area) {
  return area.some(([x, y], index) => x !== saved[index]?.[0] || y !== saved[index]?.[1]);
}

export function moveCorner(area: Area, index: number, point: Point): Area {
  const next: [Point, Point, Point, Point] = [...area];
  next[index] = point;
  return next;
}

const clamp = (n: number) => Math.max(0, Math.min(1, n));

export function dragPoint(
  [x, y]: Point,
  dx: number,
  dy: number,
  { width, height }: Pick<DOMRect, "width" | "height">,
): Point {
  return [clamp(x + dx / width), clamp(y + dy / height)];
}

const directions: Readonly<Record<string, Point>> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, -1],
  ArrowDown: [0, 1],
};

export function nudge([x, y]: Point, key: string): Point | undefined {
  const direction = Object.hasOwn(directions, key) ? directions[key] : undefined;
  if (!direction) return;
  const [dx, dy] = direction;
  return [clamp(x + dx / 100), clamp(y + dy / 100)];
}

/** One SVG path instead of a DOM node per changed cell. */
export function changePath(marks: readonly number[]) {
  return marks.map((index) => `M${index % 160} ${Math.floor(index / 160)}h1v1h-1z`).join("");
}
