import { expect, test } from "bun:test";
import { crc32, deflateRawSync } from "node:zlib";
import { nth } from "../../__tests__/items";
import { inspectSelection } from "../data/import-selection";

type Entry = {
  path: string;
  content?: string | Buffer;
  attributes?: number;
  extra?: Buffer;
  stored?: boolean;
  descriptor?: boolean;
  declared?: number;
};

function payload(entry: Entry) {
  const { path, stored } = entry;
  const defaults = path.endsWith("/")
    ? { content: "", attributes: 0x41ed0010 }
    : { content: "cube([3, 2, 1]);", attributes: 0x81a40000 };
  const { content: value = defaults.content, attributes = defaults.attributes } = entry;
  const content = Buffer.from(value);
  return {
    content,
    data: stored ? content : deflateRawSync(content),
    attributes,
  };
}

function zipEntry(entry: Entry, offset: number) {
  const { path, extra = Buffer.alloc(0), descriptor, stored } = entry;
  const name = Buffer.from(path);
  const { content, data, attributes } = payload(entry);
  const local = Buffer.alloc(30);
  local.writeUInt32LE(0x04034b50);
  local.writeUInt16LE(20, 4);
  local.writeUInt16LE(descriptor ? 0x808 : 0x800, 6);
  local.writeUInt16LE(stored ? 0 : 8, 8);
  local.writeUInt32LE(crc32(content), 14);
  local.writeUInt32LE(data.length, 18);
  const { declared = content.length } = entry;
  local.writeUInt32LE(declared, 22);
  local.writeUInt16LE(name.length, 26);
  local.writeUInt16LE(extra.length, 28);
  const central = Buffer.alloc(46);
  central.writeUInt32LE(0x02014b50);
  central.writeUInt16LE(0x314, 4);
  local.copy(central, 6, 4);
  central.writeUInt32LE(attributes, 38);
  central.writeUInt32LE(offset, 42);
  const parts = [local, name, extra, data];
  if (descriptor) {
    const trailer = Buffer.alloc(16);
    trailer.writeUInt32LE(0x08074b50);
    local.copy(trailer, 4, 14, 26);
    local.fill(0, 14, 26);
    parts.push(trailer);
  }
  return { local: Buffer.concat(parts), index: Buffer.concat([central, name, extra]) };
}

// Write actual stored and raw-deflate entries, retaining duplicate paths and
// allowing inconsistent metadata in negative cases.
function zip(entries: Entry[], comment = "") {
  const locals: Buffer[] = [];
  const directory: Buffer[] = [];
  let offset = 0;
  for (const entry of entries) {
    const record = zipEntry(entry, offset);
    locals.push(record.local);
    directory.push(record.index);
    offset += record.local.length;
  }
  const index = Buffer.concat(directory);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50);
  end.writeUInt16LE(entries.length, 8);
  end.writeUInt16LE(entries.length, 10);
  end.writeUInt32LE(index.length, 12);
  end.writeUInt32LE(offset, 16);
  end.writeUInt16LE(Buffer.byteLength(comment), 20);
  return Buffer.concat([...locals, index, end, Buffer.from(comment)]);
}

function bundle(bytes: Buffer) {
  return new File([Uint8Array.from(bytes)], "designs.ZIP");
}

function paths(...names: string[]) {
  return bundle(zip(names.map((path) => ({ path }))));
}

test("reads ZIP64 sizes and directory offsets without confusing the 32-bit sentinels for sizes", async () => {
  // Python zipfile, ZIP64_LIMIT = 1, ZIP_DEFLATED, writestr("clip.scad", "cube(1);").
  const bytes = Buffer.from(
    "UEsDBC0AAAAIALyyk11or5ok//////////8JABQAY2xpcC5zY2FkAQAQAAgAAAAAAAAACgAAAAAAAABL" +
      "Lk1K1TDUtAYAUEsBAi0DLQAAAAgAvLKTXWivmiT//////////wkAFAAAAAAAAAAAAIABAAAAAGNsaXAu" +
      "c2NhZAEAEAAIAAAAAAAAAAoAAAAAAAAAUEsGBiwAAAAAAAAALQAtAAAAAAAAAAAAAQAAAAAAAAABAAAA" +
      "AAAAAEsAAAAAAAAARQAAAAAAAABQSwYHAAAAAJAAAAAAAAAAAQAAAFBLBQYAAAAAAQABAEsAAABFAAAA" +
      "AAA=",
    "base64",
  );
  expect((await inspectSelection([bundle(bytes)]))[0]).toMatchObject({ member: "clip.scad", size: 8 });
  bytes[bytes.indexOf("PK\x06\x07") + 8] = 0;
  await expect(inspectSelection([bundle(bytes)])).rejects.toThrow(/invalid/i);
});

test("expands only the bundle in place, preserving exact paths, sizes, order and source objects", async () => {
  const plate = zip([{ path: "3D/3dmodel.model", content: "<model/>" }]);
  const archive = bundle(
    zip(
      [
        { path: "PLA/", stored: true },
        { path: "PLA/Cafe\u0301.3mf", content: plate, descriptor: true },
        { path: "ABS/Cafe\u0301.3mf", content: plate, stored: true },
        { path: "ABS/" },
        { path: "a/b/c/d/e/f/g/clip.scad", content: "cube(1);" },
      ],
      "Export PK\x05\x06 with a comment",
    ),
  );
  const loose = new File([Uint8Array.from(plate)], "Cafe\u0301.3mf");
  const last = new File(["v 0 0 0"], "clip.obj");
  const selected = await inspectSelection([loose, archive, last]);
  expect(selected.map(({ file, ...item }) => item)).toEqual([
    { name: "Cafe\u0301.3mf", size: plate.length },
    { name: "Cafe\u0301.3mf", size: plate.length, member: "PLA/Cafe\u0301.3mf" },
    { name: "Cafe\u0301.3mf", size: plate.length, member: "ABS/Cafe\u0301.3mf" },
    { name: "clip.scad", size: 8, member: "a/b/c/d/e/f/g/clip.scad" },
    { name: "clip.obj", size: 7 },
  ]);
  for (const entry of selected.slice(1, 4)) expect(entry.file).toBe(archive);
});

test("inspects large stored designs with bounded reads even with a maximum-length ZIP comment", async () => {
  const archive = bundle(
    zip([{ path: "part.stl", content: Buffer.alloc(1024 * 1024), stored: true }], "z".repeat(65535)),
  );
  const slice = archive.slice.bind(archive);
  archive.arrayBuffer = async () => {
    throw new Error("Read the whole archive");
  };
  let read = 0;
  archive.slice = (start = 0, end = archive.size) => {
    const chunk = slice(start, end);
    read += chunk.size;
    return chunk;
  };
  expect(nth(await inspectSelection([archive]), 0).size).toBe(1024 * 1024);
  expect(read).toBeLessThan(70_000);
});

test("a ZIP that becomes unreadable is a device error, not a claim of corruption", async () => {
  const archive = paths("clip.scad");
  archive.slice = () => {
    throw new DOMException("file no longer available", "NotReadableError");
  };
  await expect(inspectSelection([archive])).rejects.toThrow(/read.*device/i);
});

test("requires one nonempty bundle at most and never skips an unsupported or incomplete member", async () => {
  const ok = paths("part.stl");
  await expect(inspectSelection([ok, ok])).rejects.toThrow(/one ZIP/i);
  for (const empty of [paths(), paths("empty/")]) {
    await expect(inspectSelection([new File(["a"], "a.stl"), empty])).rejects.toThrow(/at least one/i);
  }
  await expect(inspectSelection([paths("ok.stl", "doc.txt")])).rejects.toThrow(/CAD/i);
  await expect(inspectSelection([paths("ok.stl", "sub/B.zip")])).rejects.toThrow(/nested/i);
  await expect(inspectSelection([paths("ok.stl", "x.part")])).rejects.toThrow(/download/i);
  await expect(inspectSelection([bundle(zip([{ path: "clip.step", content: "" }]))])).rejects.toThrow(/empty/i);
});

test("counts directories toward 128 ZIP entries but only designs toward the combined 32", async () => {
  const folders = Array.from({ length: 96 }, (_, i) => `folder${i}/`);
  const files = Array.from({ length: 32 }, (_, i) => `clip${i}.scad`);
  const full = paths(...folders, ...files);
  expect(await inspectSelection([full])).toHaveLength(32);
  await expect(inspectSelection([full, new File(["mesh"], "a.stl")])).rejects.toThrow(/32/);
  await expect(inspectSelection([paths(...files, "extra.step")])).rejects.toThrow(/32/);
  await expect(inspectSelection([paths(...folders, ...files, "more/")])).rejects.toThrow(/128/);
});

test("checks declared expansion cumulatively without decompressing data", async () => {
  const archive = (size: number) =>
    bundle(
      zip([
        { path: "a.stl", declared: 256 * 1024 ** 2 },
        { path: "b.stl", declared: size },
      ]),
    );
  expect(await inspectSelection([archive(256 * 1024 ** 2)])).toHaveLength(2);
  await expect(inspectSelection([archive(256 * 1024 ** 2 + 1)])).rejects.toThrow(/unpack/i);
});

test("unsafe paths and directory segments invalidate the whole ZIP", async () => {
  for (const path of [
    "/a.stl",
    "C:/a.stl",
    "a\\b.stl",
    "a//b.stl",
    "a/../",
    "./x.stl",
    "x.\u0020/a.stl",
    "a:b.stl",
    "NUL.stl",
    "com².obj",
    "LPT0 /x.step",
    "a\u202elts.stl",
    "a∕b.stl",
    "a／b.stl",
    "．．/x.stl",
    "a/b/c/d/e/f/g/h/i.stl",
    "\uFEFFx.stl",
    "a*/b.stl",
    "a\u0000.stl",
  ]) {
    await expect(inspectSelection([paths("valid.step", path)])).rejects.toThrow(/unsafe/i);
  }
});

test("rejects duplicate paths, normalized aliases and file vs. directory conflicts including implicit parents", async () => {
  for (const [left, right] of [
    ["same.stl", "same.stl"],
    ["a/", "a/"],
    ["É.stp", "e\u0301.stp"],
    ["Ｇ.stl", "G.stl"],
    ["Models/a.stl", "models/b.stl"],
    ["model.stl", "model.stl/"],
    ["part.stl", "PART.stl/other.obj"],
  ] as const) {
    await expect(inspectSelection([paths("ok.stp", left, right)])).rejects.toThrow(/unsafe/i);
    await expect(inspectSelection([paths("ok.stp", right, left)])).rejects.toThrow(/unsafe/i);
  }
});

test("rejects links, special types, ambiguous extra fields and nonempty directories", async () => {
  for (const attributes of [0xa1ff0000, 0x10000000, 0x40000000, 0x10, 0x400, 8, 0x40]) {
    await expect(inspectSelection([bundle(zip([{ path: "x.obj", attributes }]))])).rejects.toThrow(/unsafe/i);
  }
  for (const id of [0x7075, 0x000d, 0x756e]) {
    const extra = Buffer.alloc(4);
    extra.writeUInt16LE(id);
    await expect(inspectSelection([bundle(zip([{ path: "x.obj", extra }]))])).rejects.toThrow(/unsafe/i);
  }
  const hidden = bundle(zip([{ path: "x.obj" }, { path: "other/", content: "hidden" }]));
  await expect(inspectSelection([hidden])).rejects.toThrow(/invalid/i);
});

test("rejects malformed or inconsistent ZIP headers, encrypted and unsupported entries", async () => {
  const good = zip([{ path: "a.stl" }]);
  const central = good.indexOf("PK\x01\x02");
  const end = good.length - 22;
  for (const bytes of [Buffer.from("not a zip"), good.subarray(0, -1), Buffer.concat([Buffer.from("prefix"), good])]) {
    await expect(inspectSelection([bundle(bytes)])).rejects.toThrow(/invalid/i);
  }
  for (const offsets of [
    [0],
    [30],
    [30, central + 46],
    [central],
    [central + 16],
    [central + 24],
    [central + 42],
    [6, central + 8],
    [8, central + 10],
    [end + 4],
    [end + 8],
    [end + 12],
    [end + 16],
  ]) {
    const bytes = Buffer.from(good);
    for (const offset of offsets) bytes[offset] = 0xff;
    await expect(inspectSelection([bundle(bytes)])).rejects.toThrow(/invalid/i);
  }
});

test("rejects an unlisted local entry or overlapping ranges even if the listed headers agree", async () => {
  const first = zipEntry({ path: "a.stl" }, 0);
  const good = zip([{ path: "a.stl" }, { path: "b.stl" }]);
  const central = good.indexOf("PK\x01\x02");
  const hidden = Buffer.concat([good.subarray(0, central), good.subarray(central + first.index.length)]);
  hidden.writeUInt16LE(1, hidden.length - 14);
  hidden.writeUInt16LE(1, hidden.length - 12);
  hidden.writeUInt32LE(first.index.length, hidden.length - 10);
  await expect(inspectSelection([bundle(hidden)])).rejects.toThrow(/invalid/i);
  const overlap = Buffer.from(good);
  overlap.writeUInt32LE(first.local.length, 18);
  overlap.writeUInt32LE(first.local.length, central + 20);
  await expect(inspectSelection([bundle(overlap)])).rejects.toThrow(/invalid/i);
});

test("checks descriptor values when a streaming writer leaves the local sizes blank", async () => {
  const bytes = zip([{ path: "x.stl", descriptor: true }]);
  bytes[bytes.indexOf("PK\x07\x08") + 12] = 0;
  await expect(inspectSelection([bundle(bytes)])).rejects.toThrow(/invalid/i);
});

test("a streaming ZIP64 descriptor uses both full-width sizes", async () => {
  const bytes = zip([{ path: "clip.stl", descriptor: true }]);
  const at = bytes.indexOf("PK\x07\x08") + 8;
  const sizes = Buffer.alloc(16);
  sizes.writeBigUInt64LE(BigInt(bytes.readUInt32LE(at)));
  sizes.writeBigUInt64LE(BigInt(bytes.readUInt32LE(at + 4)), 8);
  const expanded = Buffer.concat([bytes.subarray(0, at), sizes, bytes.subarray(at + 8)]);
  expanded.writeUInt32LE(at + 16, expanded.length - 6);
  expect(nth(await inspectSelection([bundle(expanded)]), 0).member).toBe("clip.stl");
  expanded[at + 12] = 1;
  await expect(inspectSelection([bundle(expanded)])).rejects.toThrow(/invalid/i);
});
