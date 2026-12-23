import { checkSize, PreviewProblem } from "./limits";

type Size = { width: number; height: number };

function requireImage(valid: boolean): asserts valid {
  if (!valid) throw new PreviewProblem("This image is invalid or unsupported.");
}

function dimensions(width: number, height: number): Size {
  requireImage(width > 0 && height > 0);
  checkSize(Math.max(width, height), 8192);
  checkSize(width * height, 16_000_000);
  return { width, height };
}

function png(view: DataView) {
  requireImage(view.getUint32(0) === 0x89504e47 && view.getUint32(4) === 0x0d0a1a0a);
  requireImage(view.getUint32(8) === 13);
  requireImage(view.getUint32(12) === 0x49484452); // IHDR
  dimensions(view.getUint32(16), view.getUint32(20));
  let offset = 33;
  for (let i = 0; i < 1024; i++) {
    const tag = view.getUint32(offset + 4);
    offset += 12 + view.getUint32(offset);
    requireImage(offset <= view.byteLength);
    requireImage(tag !== 0x6163544c); // No animated PNG (acTL).
    if (tag === 0x49444154) return; // IDAT
  }
  throw new PreviewProblem("This image has too many metadata chunks.");
}

function jpegSegment(view: DataView, cursor: number) {
  requireImage(view.getUint8(cursor++) === 0xff);
  while (view.getUint8(cursor) === 0xff) cursor++;
  const tag = view.getUint8(cursor++);
  const length = view.getUint16(cursor);
  requireImage(length >= 2 && cursor + length <= view.byteLength);
  return { tag, length, start: cursor };
}

function jpeg(view: DataView) {
  requireImage(view.getUint16(0) === 0xffd8);
  let cursor = 2;
  for (let i = 0; i < 1024; i++) {
    const { tag, length, start } = jpegSegment(view, cursor);
    if ([0xc0, 0xc1, 0xc2].includes(tag)) {
      requireImage(length >= 11);
      dimensions(view.getUint16(start + 5), view.getUint16(start + 3));
      return;
    }
    // Skip application metadata, comments, tables and restart interval, not other frame types.
    const application = (tag & 0xf0) === 0xe0;
    requireImage(application || [0xfe, 0xdb, 0xc4, 0xdd].includes(tag));
    cursor = start + length;
  }
  throw new PreviewProblem("This image has too many metadata segments.");
}

function webpFrame(view: DataView, offset: number, length: number, lossless: boolean): Size {
  requireImage(length >= (lossless ? 5 : 10));
  if (lossless) {
    requireImage(view.getUint8(offset) === 0x2f);
    const bits = view.getUint32(offset + 1, true);
    return dimensions(1 + (bits & 0x3fff), 1 + ((bits >>> 14) & 0x3fff));
  }
  requireImage(view.getUint16(offset + 3) === 0x9d01 && view.getUint8(offset + 5) === 0x2a);
  return dimensions(view.getUint16(offset + 6, true) & 0x3fff, view.getUint16(offset + 8, true) & 0x3fff);
}

function* webpChunks(view: DataView) {
  requireImage(view.getUint32(0) === 0x52494646 && view.getUint32(8) === 0x57454250); // RIFF WEBP
  requireImage(view.getUint32(4, true) === view.byteLength - 8);
  let offset = 12;
  for (let i = 0; i < 64; i++) {
    const tag = String.fromCharCode(...new Uint8Array(view.buffer, view.byteOffset + offset, 4));
    const length = view.getUint32(offset + 4, true);
    const start = offset + 8;
    offset = start + length + (length % 2);
    requireImage(offset <= view.byteLength);
    yield { tag, start, length };
  }
  throw new PreviewProblem("This image has too many metadata chunks.");
}

function webpCanvas(view: DataView, start: number, length: number) {
  requireImage(start === 20 && length === 10);
  requireImage(!(view.getUint8(start) & 2)); // Animation flag.
  const width = view.getUint32(start + 3, true) >>> 8;
  const height = view.getUint32(start + 6, true) >>> 8;
  return dimensions(width + 1, height + 1);
}

function checkCanvas(frame: Size, canvas?: Size) {
  if (canvas) requireImage(canvas.width === frame.width && canvas.height === frame.height);
}

function webp(view: DataView) {
  let canvas: Size | undefined;
  for (const { tag, start, length } of webpChunks(view)) {
    if (tag === "VP8X") {
      canvas = webpCanvas(view, start, length);
    } else if (["VP8 ", "VP8L"].includes(tag)) {
      checkCanvas(webpFrame(view, start, length, tag === "VP8L"), canvas);
      return;
    } else {
      requireImage(!!canvas);
      requireImage(["ICCP", "ALPH"].includes(tag));
    }
  }
}

// Never send the original URL or its response type to an image element. The
// browser still checks the full codec stream once its decoded size is bounded.
export function raster(ext: string, bytes: Uint8Array<ArrayBuffer>) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (ext === "png") png(view);
  else if (ext === "webp") webp(view);
  else jpeg(view);
  return new Blob([bytes], { type: `image/${ext}` });
}
