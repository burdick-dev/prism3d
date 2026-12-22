import { checkSize } from "./limits";

export type Pose = { turn: number; tilt: number };

// Orthographic projection, Z up. Refit each view with the same scale on all axes.
function project(mesh: Float32Array, { turn, tilt }: Pose, width: number, height: number) {
  const rad = Math.PI / 180;
  const [c, s] = [Math.cos(turn * rad), Math.sin(turn * rad)];
  const [ct, st] = [Math.cos(tilt * rad), Math.sin(tilt * rad)];
  const points = new Float64Array(mesh.length);
  let left = Infinity;
  let right = -Infinity;
  let top = Infinity;
  let bottom = -Infinity;
  for (let i = 0; i < mesh.length; i += 3) {
    const mx = mesh[i] ?? 0;
    const my = mesh[i + 1] ?? 0;
    const mz = mesh[i + 2] ?? 0;
    const x = mx * c - my * s;
    const back = mx * s + my * c;
    const y = -back * st - mz * ct;
    points[i] = x;
    points[i + 1] = y;
    points[i + 2] = -back * ct + mz * st;
    left = Math.min(x, left);
    right = Math.max(x, right);
    top = Math.min(y, top);
    bottom = Math.max(y, bottom);
  }
  const scale = 0.9 * Math.min(width / (right - left), height / (bottom - top));
  for (let i = 0; i < points.length; i += 3) {
    points[i] = width / 2 + ((points[i] ?? 0) - (left + right) / 2) * scale;
    points[i + 1] = height / 2 + ((points[i + 1] ?? 0) - (top + bottom) / 2) * scale;
    points[i + 2] = (points[i + 2] ?? 0) * scale;
  }
  return points;
}

type Frame = {
  width: number;
  depth: Float64Array;
  pixels: Uint8ClampedArray<ArrayBuffer>;
  work: number;
};

function inside(u: number, v: number) {
  return u >= 0 && v >= 0 && u + v <= 1;
}

// Resolve intersecting faces per pixel. Store lighting as alpha; Canvas
// supplies the actual color from the theme.
function shadePixel(frame: Frame, pixel: number, u: number, v: number, depth: number, shade: number) {
  if (!inside(u, v)) return;
  // A pixel outside the frame has no depth, and nothing is drawn there.
  const nearest = frame.depth[pixel];
  if (nearest === undefined || nearest >= depth) return;
  frame.depth[pixel] = depth;
  frame.pixels[pixel * 4 + 3] = shade;
}

function paint(frame: Frame, p: Float64Array, i: number) {
  const x = p[i] ?? 0;
  const y = p[i + 1] ?? 0;
  const z = p[i + 2] ?? 0;
  const x1 = p[i + 3] ?? 0;
  const y1 = p[i + 4] ?? 0;
  const x2 = p[i + 6] ?? 0;
  const y2 = p[i + 7] ?? 0;
  const ax = x1 - x;
  const ay = y1 - y;
  const az = (p[i + 5] ?? 0) - z;
  const bx = x2 - x;
  const by = y2 - y;
  const bz = (p[i + 8] ?? 0) - z;
  const nx = ay * bz - az * by;
  const ny = az * bx - ax * bz;
  const nz = ax * by - ay * bx;
  if (!nz) return;
  const light = Math.abs(-0.4 * nx - 0.6 * ny + 0.69 * nz) / Math.hypot(nx, ny, nz);
  const shade = Math.round(80 + 175 * light);
  const left = Math.floor(Math.min(x, x1, x2));
  const right = Math.ceil(Math.max(x, x1, x2));
  const top = Math.floor(Math.min(y, y1, y2));
  const bottom = Math.ceil(Math.max(y, y1, y2));
  // Triangle count alone doesn't bound the cost of repeatedly covering the screen.
  frame.work += (right - left) * (bottom - top);
  checkSize(frame.work, 32_000_000);
  for (let row = top; row < bottom; row++) {
    const dy = row + 0.5 - y;
    for (let col = left; col < right; col++) {
      const dx = col + 0.5 - x;
      const u = (dx * by - dy * bx) / nz;
      const v = (dy * ax - dx * ay) / nz;
      shadePixel(frame, row * frame.width + col, u, v, z + u * az + v * bz, shade);
    }
  }
}

export function renderFrame(mesh: Float32Array, pose: Pose, width: number, height: number) {
  const points = project(mesh, pose, width, height);
  const frame: Frame = {
    width,
    depth: new Float64Array(width * height).fill(-Infinity),
    pixels: new Uint8ClampedArray(width * height * 4),
    work: 0,
  };
  for (let i = 0; i < points.length; i += 9) paint(frame, points, i);
  return frame.pixels;
}
