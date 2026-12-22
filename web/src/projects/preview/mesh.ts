import { checkSize, PreviewProblem, plainText } from "./limits";

export const maxTriangles = 50_000;
export const packedBytes = maxTriangles * 36;

function valid(condition: boolean): asserts condition {
  if (!condition) throw new PreviewProblem("This model is invalid or uses unsupported geometry.");
}

function coordinate(value: number) {
  valid(Math.abs(value) <= 10_000_000);
  return value;
}

function decimal(word: string) {
  valid(/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$/i.test(word));
  return coordinate(Number(word));
}

// Bound each record before splitting it into fields; never materialize all lines at once.
function* records(bytes: Uint8Array, comments: boolean) {
  let count = 0;
  for (const [line] of plainText(bytes).matchAll(/[^\r\n]+/g)) {
    checkSize(++count, 400_000);
    checkSize(line.length, 4096);
    const text = (comments ? (line.split("#", 1)[0] ?? "") : line).trim();
    if (text) yield text.split(/\s+/);
  }
}

function asciiStl(bytes: Uint8Array) {
  const lines = records(bytes, false);
  function expectLine(first: string, second?: string) {
    const { value } = lines.next();
    valid(!!value && value[0] === first);
    if (second) valid(value[1] === second);
    return value.slice(second ? 2 : 1);
  }

  expectLine("solid");
  const data: number[] = [];
  for (const [tag, ...args] of lines) {
    if (tag === "endsolid") {
      valid(!!lines.next().done);
      return new Float32Array(data);
    }
    checkSize(data.length / 9 + 1, maxTriangles);
    valid(tag === "facet");
    valid(args[0] === "normal");
    valid(args.length === 4);
    args.slice(1).forEach(decimal);
    valid(!expectLine("outer", "loop").length);
    for (let i = 0; i < 3; i++) {
      const point = expectLine("vertex");
      valid(point.length === 3);
      data.push(...point.map(decimal));
    }
    valid(!expectLine("endloop").length);
    valid(!expectLine("endfacet").length);
  }
  throw new PreviewProblem("This model is incomplete.");
}

function binary(view: DataView, count: number, start: number, stride: number) {
  valid(Number.isInteger(count));
  checkSize(count, maxTriangles);
  const data = new Float32Array(count * 9);
  for (let i = 0; i < count; i++) {
    const offset = start + i * stride;
    for (let j = 0; j < 9; j++) {
      data[i * 9 + j] = coordinate(view.getFloat32(offset + j * 4, true));
    }
  }
  return data;
}

function stl(bytes: Uint8Array, view: DataView) {
  // A binary header can start with "solid". Check its exact record layout first.
  if (bytes.length < 84) return asciiStl(bytes);
  const count = view.getUint32(80, true);
  if (count * 50 + 84 !== bytes.length) return asciiStl(bytes);
  // Each record contains a normal, nine vertex coordinates, and an attribute word.
  const data = binary(view, count, 84 + 12, 50);
  for (let i = 84; i < bytes.length; i += 50) {
    coordinate(view.getFloat32(i, true));
    coordinate(view.getFloat32(i + 4, true));
    coordinate(view.getFloat32(i + 8, true));
  }
  return data;
}

function index(word: string | undefined, count: number) {
  valid(word !== undefined && /^-?\d+$/.test(word));
  const n = Number(word);
  const position = n < 0 ? count + n : n - 1;
  valid(position >= 0 && position < count);
  return position;
}

type Point = [number, number, number];
type Obj = { v: Point[]; vt: number; vn: number; data: number[] };

function faceVertex(word: string, obj: Obj) {
  const parts = word.split("/");
  valid(parts.length <= 3);
  if (parts.length === 2 || parts[1]) index(parts[1], obj.vt);
  if (parts.length === 3) index(parts[2], obj.vn);
  const point = obj.v[index(parts[0], obj.v.length)];
  valid(point !== undefined);
  return point;
}

function difference(a: Point, b: Point): Point {
  return [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
}

function normal(a: Point, b: Point, c: Point): Point {
  const [x, y, z] = difference(b, a);
  const [u, v, w] = difference(c, a);
  return [y * w - z * v, z * u - x * w, x * v - y * u];
}

function dot(a: Point, b: Point) {
  return a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
}

function checkQuad(a: Point, b: Point, c: Point, d: Point) {
  // The fourth corner must be in the first triangle's plane (within float
  // precision), and every turn must have the same nonzero winding.
  const n = normal(a, b, c);
  const ad = difference(d, a);
  valid(Math.abs(dot(n, ad)) <= 1e-7 * Math.hypot(...n) * Math.hypot(...ad));
  valid(dot(n, normal(b, c, d)) > 0);
  valid(dot(n, normal(c, d, a)) > 0);
  valid(dot(n, normal(d, a, b)) > 0);
}

function face(words: string[], obj: Obj) {
  valid(words.length >= 3);
  if (words.length > 4) {
    throw new PreviewProblem("This face is too large. Only triangles and convex quads are supported.");
  }
  checkSize(obj.data.length / 9 + words.length - 2, maxTriangles);
  const [a, b, c, d] = words.map((word) => faceVertex(word, obj));
  valid(a !== undefined && b !== undefined && c !== undefined);
  obj.data.push(...a, ...b, ...c);
  if (d) {
    checkQuad(a, b, c, d);
    obj.data.push(...a, ...c, ...d);
  }
}

function objRecord(obj: Obj, tag: string, args: string[]) {
  if (tag === "v") {
    checkSize(obj.v.length + 1, maxTriangles * 3);
    valid([3, 4, 6, 7].includes(args.length));
    const [x = 0, y = 0, z = 0] = args.map(decimal).map(Math.fround);
    obj.v.push([x, y, z]);
  } else if (tag === "vt" || tag === "vn") {
    valid(args.length <= 3);
    valid(args.length >= { vn: 3, vt: 1 }[tag]);
    args.forEach(decimal);
    obj[tag]++;
  } else {
    // Names and material references are inert. Never resolve a path or a URL.
    valid(["o", "g", "s", "mtllib", "usemtl"].includes(tag));
  }
}

function wavefront(bytes: Uint8Array) {
  const obj: Obj = { v: [], vt: 0, vn: 0, data: [] };
  for (const [tag = "", ...args] of records(bytes, true)) {
    if (tag === "f") face(args, obj);
    else objRecord(obj, tag, args);
  }
  return new Float32Array(obj.data);
}

function parse(ext: string, bytes: Uint8Array) {
  if (ext === "obj") return wavefront(bytes);
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (ext === "3mf") return binary(view, view.byteLength / 36, 0, 36);
  return stl(bytes, view);
}

function hasArea(data: Float32Array, i: number) {
  const [x = 0, y = 0, z = 0, x1 = 0, y1 = 0, z1 = 0, x2 = 0, y2 = 0, z2 = 0] = data.subarray(i, i + 9);
  const [ax, ay, az] = [x1 - x, y1 - y, z1 - z];
  const [bx, by, bz] = [x2 - x, y2 - y, z2 - z];
  return ax * by !== ay * bx || ay * bz !== az * by || az * bx !== ax * bz;
}

export function triangles(ext: string, bytes: Uint8Array) {
  const data = parse(ext, bytes);
  valid(data.length > 0);
  for (let i = 0; i < data.length; i += 9) {
    valid(hasArea(data, i));
  }
  return data;
}
