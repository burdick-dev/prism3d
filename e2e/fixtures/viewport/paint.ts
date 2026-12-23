import { height, type Point, width } from "./contract";

const corners = [
  [-1, -1, -1],
  [1, -1, -1],
  [1, 1, -1],
  [-1, 1, -1],
  [-1, -1, 1],
  [1, -1, 1],
  [1, 1, 1],
  [-1, 1, 1],
] as const;
const edges = [
  [0, 1],
  [1, 2],
  [2, 3],
  [3, 0],
  [4, 5],
  [5, 6],
  [6, 7],
  [7, 4],
  [0, 4],
  [1, 5],
  [2, 6],
  [3, 7],
] as const;

export function project(turns: number): readonly Point[] {
  const angle = (turns * Math.PI) / 8;
  const c = Math.cos(angle);
  const s = Math.sin(angle);
  return corners.map(([x, y, z]) => [
    width / 2 + 34 * (x * c - z * s),
    height / 2 + 34 * (y * 0.8 + (z * c + x * s) * 0.6),
  ]);
}

export function paint(context: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D, points: readonly Point[]) {
  context.fillStyle = "#171c26";
  context.fillRect(0, 0, width, height);
  context.strokeStyle = "#9ee7d4";
  context.lineWidth = 2;
  context.beginPath();
  for (const [from, to] of edges) {
    const start = points[from];
    const end = points[to];
    if (!start || !end) continue;
    context.moveTo(...start);
    context.lineTo(...end);
  }
  context.stroke();
}
