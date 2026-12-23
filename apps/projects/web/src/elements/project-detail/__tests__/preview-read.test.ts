import { expect, test } from "bun:test";
import { member } from "../../../screen/__tests__/fixture";
import { readPreview } from "../preview/read-preview";

const headers = { "Content-Type": "application/octet-stream" };

async function read(reply: Response, name = "notes.txt", size: number | null = null) {
  return readPreview(
    "clip",
    { id: "old", file_name: name, size },
    {
      session: member,
      signal: new AbortController().signal,
      request: async () => reply,
    },
  );
}

test("the reader also rejects unsupported types if invoked outside the list", async () => {
  await expect(read(new Response("opaque", { headers }), "clip.step")).rejects.toThrow(/not supported/i);
});

test("refuses invalid UTF-8, binary controls, empty bodies and non-attachment responses", async () => {
  for (const reply of [
    new Response(new Uint8Array([0xc0, 0xaf]), { headers }),
    new Response("clip\0", { headers }),
    new Response(null, { headers }),
    new Response("login", { headers: { "Content-Type": "text/html" } }),
    new Response("partial", { status: 206, headers }),
    new Response("unsafe", { headers: { "Content-Type": "image/svg+xml" } }),
    new Response("truncated", { headers: { ...headers, "Content-Length": "100" } }),
  ]) {
    await expect(read(reply)).rejects.toThrow();
  }
});

test("rejects redirects, malformed lengths and bodies shorter than the saved revision", async () => {
  const redirected = new Response("sign-in", { headers });
  Object.defineProperty(redirected, "redirected", { value: true });
  await expect(read(redirected)).rejects.toThrow();
  await expect(read(new Response("short", { headers }), "notes.txt", 7)).rejects.toThrow(/incomplete/i);
  const malformed = new Response("secret", { headers: { ...headers, "Content-Length": "0x6" } });
  await expect(read(malformed)).rejects.toThrow();
});

test("rejects oversized advertised and streamed data, cancelling instead of waiting for more", async () => {
  for (const length of ["524289", null]) {
    let cancelled = false;
    const body = new ReadableStream({
      start(controller) {
        controller.enqueue(new Uint8Array(524288));
        controller.enqueue(new Uint8Array(1));
      },
      cancel() {
        cancelled = true;
      },
    });
    const fields = new Headers(headers);
    if (length) fields.set("Content-Length", length);
    await expect(read(new Response(body, { headers: fields }))).rejects.toThrow(/too large/i);
    expect(cancelled).toBe(true);
  }
});

function binary(base64: string) {
  return Uint8Array.from(atob(base64), (char) => char.charCodeAt(0));
}

const png = binary("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=");
const lossy = binary("UklGRiIAAABXRUJQVlA4IBYAAAAwAQCdASoBAAEADsD+JaQAA3AAAAAA");
const lossless = binary("UklGRhoAAABXRUJQVlA4TA0AAAAvAAAAEAcQERGIiP4HAA==");
// APP0 with two bytes of metadata, then a progressive SOF declaring a 2x1 image.
const jpeg = new Uint8Array([255, 216, 255, 224, 0, 4, 1, 2, 255, 194, 0, 11, 8, 0, 1, 0, 2, 1, 1, 17, 0, 255, 217]);

function extendedWebp() {
  const bytes = new Uint8Array(lossy.length + 18);
  bytes.set(lossy.subarray(0, 12));
  bytes[4] = (bytes[4] ?? 0) + 18;
  bytes.set(new TextEncoder().encode("VP8X"), 12);
  bytes[16] = 10;
  bytes.set(lossy.subarray(12), 30);
  return bytes;
}

test.each([
  ["a.png", png, "image/png"],
  ["a.JPG", jpeg, "image/jpeg"],
  ["a.webp", lossy, "image/webp"],
  ["b.webp", lossless, "image/webp"],
  ["c.webp", extendedWebp(), "image/webp"],
] as const)("only presents matching, bounded %s bytes to the raster decoder", async (name, body, type) => {
  const result = await read(new Response(body, { headers }), name);
  expect(result).toBeInstanceOf(Blob);
  if (result instanceof Blob) expect(result.type).toEqual(type);
});

test("rejects mismatched, animated, malformed and oversized raster data before decoding", async () => {
  const huge = png.slice();
  new DataView(huge.buffer).setUint32(16, 100_000);
  const hugeJpeg = jpeg.slice();
  hugeJpeg[13] = 254;
  const hugeWebp = lossless.slice();
  hugeWebp.fill(255, 21, 24);
  const animated = extendedWebp();
  animated[20] = 2;
  const mismatch = extendedWebp();
  mismatch[24] = 80;
  for (const [name, data] of [
    ["a.png", "<svg><script/></svg>"],
    ["a.jpeg", png],
    ["a.png", huge],
    ["a.jpg", hugeJpeg],
    ["a.jpg", jpeg.slice(0, 8)],
    ["a.webp", lossless.slice(0, 18)],
    ["a.webp", hugeWebp],
    ["a.webp", animated],
    ["a.webp", mismatch],
  ] as const) {
    await expect(read(new Response(data, { headers }), name)).rejects.toThrow();
  }
});

test("bounds image metadata walks independently of the encoded file size", async () => {
  const firstPngChunk = png.subarray(0, 33);
  const pngWithManyChunks = new Uint8Array(firstPngChunk.length + 1024 * 12);
  pngWithManyChunks.set(firstPngChunk);
  await expect(read(new Response(pngWithManyChunks, { headers }), "a.png")).rejects.toThrow(
    /too many metadata chunks/i,
  );
  const jpegMetadata = new Uint8Array(2 + 1024 * 4);
  jpegMetadata.set([0xff, 0xd8]);
  for (let at = 2; at < jpegMetadata.length; at += 4) jpegMetadata.set([0xff, 0xe0, 0, 2], at);
  await expect(read(new Response(jpegMetadata, { headers }), "a.jpg")).rejects.toThrow(/too many metadata segments/i);
});

test("extended WebP allows bounded color-profile metadata before the matching frame", async () => {
  const bare = extendedWebp();
  const color = Uint8Array.from([0x49, 0x43, 0x43, 0x50, 2, 0, 0, 0, 0x10, 0x20]);
  const complete = new Uint8Array(bare.length + color.length);
  complete.set(bare.subarray(0, 30));
  complete.set(color, 30);
  complete.set(bare.subarray(30), 30 + color.length);
  new DataView(complete.buffer).setUint32(4, complete.length - 8, true);
  expect(await read(new Response(complete, { headers }), "a.webp")).toBeInstanceOf(Blob);
  complete[30] = 0;
  await expect(read(new Response(complete, { headers }), "a.webp")).rejects.toThrow();
});

const triangle = [0, 0, 0, 0.5, 0, 0, 0, 20, 0];
const solid = `solid clip
 facet normal 0 0 1
  outer loop
   vertex 0 0 0
   vertex .5 0 0
   vertex 0 2e+1 0
  endloop
 endfacet
endsolid clip`;
const vertices = "v 0 0 0\nv .5 0 0\nv 0 20 0\n";

function binaryStl() {
  const bytes = new Uint8Array(134);
  bytes.set(new TextEncoder().encode("solid is also a valid binary header"));
  const view = new DataView(bytes.buffer);
  view.setUint32(80, 1, true);
  triangle.forEach((value, index) => {
    view.setFloat32(96 + index * 4, value, true);
  });
  return bytes;
}

const textured = `${vertices}vt 1 0\nvn 0 0 1\nusemtl blue\nf -3/1/1 -2/1/1 -1/1/1 # one triangle`;
test.each([
  ["ascii.stl", solid],
  ["binary.STL", binaryStl()],
  ["packed.3mf", new Float32Array(triangle)],
  ["textured.obj", textured],
  ["normals.obj", `${vertices}vn 0 0 1\nf 1//1 2//1 3//1`],
] as const)("decodes the correct coordinates from %s", async (name, data) => {
  expect(await read(new Response(data, { headers }), name)).toEqual(new Float32Array(triangle));
});

test("refuses incomplete geometry, non-finite numbers, invalid references and flat triangles", async () => {
  const invalid = binaryStl();
  new DataView(invalid.buffer).setFloat32(108, Number.NaN, true);
  for (const [name, data] of [
    ["a.stl", invalid],
    ["a.stl", binaryStl().slice(0, 133)],
    ["a.stl", solid.replace("endloop", "")],
    ["a.stl", solid.replace("2e+1", "Infinity")],
    ["a.stl", solid.replace("endsolid", "vertex")],
    ["a.stl", solid.replace("endsolid clip", "")],
    ["a.3mf", new Float32Array(9)],
    ["a.3mf", new Uint8Array(37)],
    ["a.3mf", new Float32Array([0, 0, Number.NaN, 1, 0, 0, 0, 1, 0])],
    ["a.obj", vertices],
    ["a.obj", `${vertices}f 1 2 0`],
    ["a.obj", `${vertices}f -4 1 2`],
    ["a.obj", `${vertices}f 1 2 3\nf 2 3 4`],
    ["a.obj", `${vertices}f 1 2 3garbage`],
    ["a.obj", `${vertices}f 1//1 2//1 3//1`],
    ["a.obj", `${vertices}f 1 2`],
    ["a.obj", `${vertices}f 1 2 3\ncall setup`],
    ["a.obj", `${vertices}v 1e200 2 3\nf 1 2 4`],
  ] as const) {
    await expect(read(new Response(data, { headers }), name)).rejects.toThrow();
  }
});

test("rejects polygon faces that cannot safely be split into two triangles", async () => {
  const concave = "v 3 0 0\nv 3 1 0\nv 1 1 0\nv 1 3 0\nv 0 3 0\nv 0 0 0\nf 1 2 3 4 5 6";
  const crossing = "v 0 0 0\nv 1 1 0\nv 0 1 0\nv 1 0 0\nf 1 2 3 4";
  const folded = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 1\nf 1 2 3 4";
  const dent = "v 0 0 0\nv 3 0 0\nv 1 1 0\nv 0 3 0\nf 1 2 3 4";
  for (const obj of [concave, crossing, folded, dent]) {
    await expect(read(new Response(obj, { headers }), "clip.obj")).rejects.toThrow();
  }
});

test("a non-axis-aligned convex quad yields its two triangles in vertex order", async () => {
  const obj = "v 0 0 0\nv 0 1 1\nv 1 1 2\nv 1 0 1\nf 1 2 3 4";
  expect(await read(new Response(obj, { headers }), "clip.obj")).toEqual(
    new Float32Array([0, 0, 0, 0, 1, 1, 1, 1, 2, 0, 0, 0, 1, 1, 2, 1, 0, 1]),
  );
});

test("a degenerate outlier cannot shrink valid faces out of view or inflate the triangle count", async () => {
  const obj = `${vertices}v 10000000 0 0\nf 1 2 3\nf 4 4 4`;
  await expect(read(new Response(obj, { headers }), "clip.obj")).rejects.toThrow();
  const packed = new Float32Array([...triangle, 0, 0, 0, 1, 1, 0, 2, 2, 0]);
  await expect(read(new Response(packed, { headers }), "clip.3mf")).rejects.toThrow();
});

test("caps 3MF output, STL counts, OBJ polygons, vertices, expanded triangles and individual lines", async () => {
  const bigStl = new Uint8Array(84 + 50_001 * 50);
  new DataView(bigStl.buffer).setUint32(80, 50_001, true);
  for (const [name, data] of [
    ["a.3mf", new Uint8Array(50_001 * 36)],
    ["a.stl", bigStl],
    ["a.obj", `${vertices}f ${"1 2 3 ".repeat(100)}`],
    ["a.obj", `${vertices.repeat(50_001)}f 1 2 3`],
    ["a.obj", `${vertices}${"f 1 2 3\n".repeat(50_001)}`],
    ["a.obj", `${vertices}f 1 2 3${" ".repeat(5000)}`],
  ] as const) {
    await expect(read(new Response(data, { headers }), name)).rejects.toThrow(/too large/i);
  }
});
