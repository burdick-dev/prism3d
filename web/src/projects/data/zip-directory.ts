// ZIP APPNOTE §4.3. Read metadata only. Library checks the actual output,
// checksums, disguised nested bundles and decoded 3MF parts when staging.
export const unsafeZip = "This ZIP has unsafe or conflicting paths or file types. Choose distinct, regular files.";
const invalidZip =
  "This ZIP is invalid or unsupported. Choose a complete, unencrypted ZIP or add the files separately.";
const sentinel = 0xffffffff;

function requireZip(valid: boolean) {
  if (!valid) throw new Error(invalidZip);
}

async function read(file: File, offset: number, length: number) {
  requireZip(offset >= 0 && offset + length <= file.size);
  try {
    const data = await file.slice(offset, offset + length).arrayBuffer();
    if (data.byteLength === length) return new DataView(data);
  } catch {
    // A file on removable storage may no longer be available.
  }
  throw new Error("Could not read the ZIP on this device. Check the file and choose it again.");
}

function uint64(view: DataView, at: number) {
  requireZip(at + 8 <= view.byteLength);
  const value = Number(view.getBigUint64(at, true));
  requireZip(Number.isSafeInteger(value));
  return value;
}

async function endRecord(file: File) {
  // A 22-byte end record can be followed by up to 65535 comment bytes.
  const length = Math.min(file.size, 22 + 0xffff);
  const tail = await read(file, file.size - length, length);
  for (let i = length - 22; i >= 0; --i) {
    if (tail.getUint32(i, true) !== 0x06054b50 || i + 22 + tail.getUint16(i + 20, true) !== length) continue;
    return { tail, i, end: file.size - length + i };
  }
  throw new Error(invalidZip);
}

type Directory = { count: number; start: number; size: number };

async function directory(file: File) {
  const { tail, i, end } = await endRecord(file);
  const count = tail.getUint16(i + 10, true);
  const size = tail.getUint32(i + 12, true);
  const start = tail.getUint32(i + 16, true);
  requireZip(tail.getUint32(i + 4, true) === 0 && tail.getUint16(i + 8, true) === count);
  if (start + size === end) return { count, start, end };
  return zip64Directory(file, end - 20, { count, start, size });
}

function checkLegacyFields(legacy: Directory, full: Directory) {
  requireZip(legacy.count === 0xffff || legacy.count === full.count);
  requireZip(legacy.size === sentinel || legacy.size === full.size);
  requireZip(legacy.start === sentinel || legacy.start === full.start);
}

async function zip64Directory(file: File, at: number, legacy: Directory) {
  const locator = await read(file, at, 20);
  requireZip(locator.getUint32(0, true) === 0x07064b50);
  requireZip(locator.getUint32(4, true) === 0);
  requireZip(locator.getUint32(16, true) === 1);
  const end = uint64(locator, 8);
  const record = await read(file, end, 56);
  requireZip(record.getUint32(0, true) === 0x06064b50);
  requireZip(end + 12 + uint64(record, 4) === at);
  const count = uint64(record, 32);
  const size = uint64(record, 40);
  const start = uint64(record, 48);
  requireZip(uint64(record, 16) === 0);
  requireZip(uint64(record, 24) === count);
  requireZip(start + size === end);
  checkLegacyFields(legacy, { count, start, size });
  return { count, start, end };
}

function zip64Field(fields: DataView) {
  let zip64: DataView | undefined;
  for (let at = 0; at < fields.byteLength; ) {
    requireZip(at + 4 <= fields.byteLength);
    const id = fields.getUint16(at, true);
    const length = fields.getUint16(at + 2, true);
    at += 4;
    requireZip(at + length <= fields.byteLength);
    // Alternate Unicode paths and Unix fields that can encode links/devices.
    if ([0x7075, 0x000d, 0x756e].includes(id)) throw new Error(unsafeZip);
    if (id === 1) {
      requireZip(!zip64);
      zip64 = new DataView(fields.buffer, fields.byteOffset + at, length);
    }
    at += length;
  }
  return zip64;
}

// ZIP64 supplies only the fields whose ordinary values are sentinels, in
// uncompressed-size, compressed-size, local-header-offset order.
function extraFields(fields: DataView) {
  const zip64 = zip64Field(fields);
  let offset = 0;
  return (value: number) => {
    if (value !== sentinel) return value;
    if (!zip64) throw new Error(invalidZip);
    const result = uint64(zip64, offset);
    offset += 8;
    return result;
  };
}

const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

function pathOf(fields: DataView, length: number) {
  try {
    return utf8.decode(new Uint8Array(fields.buffer, 0, length));
  } catch {
    throw new Error(invalidZip);
  }
}

function checkType(attributes: number, directory: boolean) {
  const unixType = (attributes >>> 16) & 0o170000;
  const type = directory ? { unix: 0o040000, forbidden: 0 } : { unix: 0o100000, forbidden: 0x10 };
  if (![0, type.unix].includes(unixType)) throw new Error(unsafeZip);
  if (attributes & (0x08 | 0x40 | 0x400 | type.forbidden)) throw new Error(unsafeZip);
}

const centralHeader = { length: 46, signature: 0x02014b50, base: 6 };
const localHeader = { length: 30, signature: 0x04034b50, base: 4 };

// Offset `base` is the version-needed field, shared by both layouts.
async function header(file: File, at: number, { length, signature, base }: typeof centralHeader) {
  const fixed = await read(file, at, length);
  requireZip(fixed.getUint32(0, true) === signature);
  const flags = fixed.getUint16(base + 2, true);
  const method = fixed.getUint16(base + 4, true);
  // Stored or deflated; only deflate options, data descriptor and UTF-8 flags.
  requireZip((flags & ~0x080e) === 0);
  requireZip([0, 8].includes(method));
  const nameLength = fixed.getUint16(base + 22, true);
  const extraLength = fixed.getUint16(base + 24, true);
  const fields = await read(file, at + length, nameLength + extraLength);
  const path = pathOf(fields, nameLength);
  const resolve = extraFields(new DataView(fields.buffer, nameLength, extraLength));
  const crc = fixed.getUint32(base + 10, true);
  const size = resolve(fixed.getUint32(base + 18, true));
  const packed = resolve(fixed.getUint32(base + 14, true));
  const next = at + length + fields.byteLength;
  return { path, flags, method, crc, size, packed, next, fixed, resolve };
}

async function directoryEntry(file: File, at: number) {
  const { fixed, resolve, next, ...item } = await header(file, at, centralHeader);
  requireZip(fixed.getUint16(34, true) === 0);
  const folder = item.path.endsWith("/");
  checkType(fixed.getUint32(38, true), folder);
  if (folder) requireZip(item.size === 0 && item.crc === 0);
  const local = resolve(fixed.getUint32(42, true));
  return { ...item, local, next: next + fixed.getUint16(32, true) };
}

type Header = Awaited<ReturnType<typeof directoryEntry>>;

function checkSizes(local: Awaited<ReturnType<typeof header>>, central: Header, deferred: boolean) {
  // Writers streaming to a non-seekable destination can defer these values
  // to a data descriptor after the compressed payload (flag bit 3).
  for (const key of ["crc", "size", "packed"] as const) {
    requireZip(local[key] === central[key] || (deferred && local[key] === 0));
  }
}

async function checkLocal(file: File, central: Header, end: number) {
  const local = await header(file, central.local, localHeader);
  requireZip(local.path === central.path);
  requireZip(local.method === central.method);
  requireZip(local.flags === central.flags);
  const deferred = (local.flags & 8) !== 0;
  checkSizes(local, central, deferred);
  if (central.method === 0) requireZip(central.size === central.packed);
  // Don't scan potentially huge gaps looking for unlisted local headers:
  // require a contiguous bundle, allowing only a standard data descriptor.
  const dataEnd = local.next + central.packed;
  if (deferred) await checkDescriptor(file, central, dataEnd, end - dataEnd);
  else requireZip(dataEnd === end);
}

async function checkDescriptor(file: File, entry: Header, at: number, length: number) {
  requireZip([12, 16, 20, 24].includes(length));
  const descriptor = await read(file, at, length);
  const crcOffset = [16, 24].includes(length) ? 4 : 0;
  if (crcOffset) requireZip(descriptor.getUint32(0, true) === 0x08074b50);
  requireZip(descriptor.getUint32(crcOffset, true) === entry.crc);
  const sizes = crcOffset + 4;
  if (length >= 20) {
    requireZip(uint64(descriptor, sizes) === entry.packed);
    requireZip(uint64(descriptor, sizes + 8) === entry.size);
  } else {
    requireZip(descriptor.getUint32(sizes, true) === entry.packed);
    requireZip(descriptor.getUint32(sizes + 4, true) === entry.size);
  }
}

export async function zipDirectory(file: File) {
  const { count, start, end } = await directory(file);
  if (count > 128) throw new Error("The ZIP unpacking limit is 128 entries including folders. Split the bundle.");
  const entries = [];
  const headers = [];
  let expanded = 0;
  let at = start;
  for (let i = 0; i < count; ++i) {
    const item = await directoryEntry(file, at);
    at = item.next;
    requireZip(at <= end);
    expanded += item.size;
    if (expanded > 512 * 1024 ** 2) {
      throw new Error("This ZIP exceeds the 512 MiB unpacking limit. Add the files separately or split the bundle.");
    }
    headers.push(item);
    entries.push({ path: item.path, size: item.size });
  }
  requireZip(at === end);
  await checkLayout(file, headers, start);
  return entries;
}

async function checkLayout(file: File, headers: Header[], start: number) {
  headers.sort((a, b) => a.local - b.local);
  requireZip((headers[0]?.local ?? start) === 0);
  for (const [index, item] of headers.entries()) {
    await checkLocal(file, item, headers[index + 1]?.local ?? start);
  }
}
