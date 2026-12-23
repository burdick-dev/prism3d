import { afterEach, expect, test } from "bun:test";
import { crc32, deflateRawSync } from "node:zlib";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import { choose, file, grouped, multipart, plan } from "../../../intake/__tests__/fixtures";
import { inspectSelection } from "../../../intake/selection";
import { cleanupProjectsFixture } from "../../../screen/__tests__/fixture";
import { open } from "./fixture";

afterEach(cleanupProjectsFixture);

interface Entry {
  readonly name: string;
  readonly attributes?: number;
  readonly declared?: number;
  readonly deferred?: boolean;
  readonly wide?: boolean;
}

function entry({ name, attributes, declared, deferred, wide }: Entry, offset: number) {
  const path = Buffer.from(name);
  const plain = Buffer.from(name.endsWith("/") ? "" : "mesh");
  const data = deflateRawSync(plain);
  const local = Buffer.alloc(30);
  local.writeUInt32LE(0x04034b50);
  local.writeUInt16LE(20, 4);
  local.writeUInt16LE(deferred ? 0x808 : 0x800, 6);
  local.writeUInt16LE(8, 8);
  local.writeUInt32LE(crc32(plain), 14);
  local.writeUInt32LE(data.length, 18);
  local.writeUInt32LE(declared ?? plain.length, 22);
  local.writeUInt16LE(path.length, 26);
  const central = Buffer.alloc(46);
  central.writeUInt32LE(0x02014b50);
  central.writeUInt16LE(0x314, 4);
  local.copy(central, 6, 4);
  central.writeUInt32LE(attributes ?? (name.endsWith("/") ? 0x41ed0010 : 0x81a40000), 38);
  central.writeUInt32LE(offset, 42);
  const parts = [local, path, data];
  if (deferred) {
    const trailer = Buffer.alloc(wide ? 24 : 16);
    trailer.writeUInt32LE(0x08074b50);
    trailer.writeUInt32LE(crc32(plain), 4);
    trailer.writeUInt32LE(data.length, 8);
    trailer.writeUInt32LE(plain.length, wide ? 16 : 12);
    local.fill(0, 14, 26);
    parts.push(trailer);
  }
  return { data: Buffer.concat(parts), index: Buffer.concat([central, path]) };
}

function archive(entries: Entry[]) {
  const local: Buffer[] = [];
  const central: Buffer[] = [];
  let offset = 0;
  for (const item of entries) {
    const part = entry(item, offset);
    local.push(part.data);
    central.push(part.index);
    offset += part.data.length;
  }
  const index = Buffer.concat(central);
  const footer = Buffer.alloc(22);
  footer.writeUInt32LE(0x06054b50);
  footer.writeUInt16LE(entries.length, 8);
  footer.writeUInt16LE(entries.length, 10);
  footer.writeUInt32LE(index.length, 12);
  footer.writeUInt32LE(offset, 16);
  return new File([Uint8Array.from(Buffer.concat([...local, index, footer]))], "designs.ZIP");
}

test("a dropped ZIP is reviewed in place and travels once with unchanged member paths", async () => {
  const api = open({ [`POST ${grouped}`]: { status: 422 } });
  const bundle = archive([{ name: "PLA/" }, { name: "PLA/Cafe\u0301.3mf" }, { name: "PETG/Cafe\u0301.3mf" }]);
  fireEvent.drop(await screen.findByRole("group", { name: "Design files" }), {
    dataTransfer: { files: [file("loose.stl"), bundle], items: [] },
  });
  await screen.findByRole("group", { name: "PETG/Cafe\u0301.3mf" });
  expect(api.sent("POST", grouped)).toEqual([]);
  await waitFor(() =>
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Save to Library" }).disabled).toBe(false),
  );
  fireEvent.click(screen.getByRole("button", { name: "Save to Library" }));
  await screen.findByRole("alert");
  const [request] = api.sent("POST", grouped);
  const { entries } = plan(request);
  expect(entries.map(({ member }) => member)).toEqual([undefined, "PLA/Cafe\u0301.3mf", "PETG/Cafe\u0301.3mf"]);
  const parts = multipart(request).getAll("bundle");
  expect(parts).toHaveLength(1);
  const [sent] = parts;
  expect(sent instanceof File && sent.name).toBe(bundle.name);
  expect(sent instanceof File && new Uint8Array(await sent.arrayBuffer())).toEqual(
    new Uint8Array(await bundle.arrayBuffer()),
  );
});

test("corrupt and oversized archives report different causes without losing an existing review", async () => {
  const api = open();
  await screen.findByLabelText("Choose files");
  choose("Choose files", file("keep.step"));
  await screen.findByRole("group", { name: "keep.step" });
  choose("Add more files", file("truncated.zip"));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("invalid_archive");
  choose("Add more files", archive([{ name: "part.stl", declared: 512 * 1024 * 1024 + 1 }]));
  await waitFor(() => expect(screen.getByRole("alert").getAttribute("data-error")).toBe("archive_limit"));
  expect(screen.getByRole("group", { name: "keep.step" }).getAttribute("aria-label")).toBe("keep.step");
  expect(api.sent("POST", grouped)).toEqual([]);
});

test("unsafe archive paths, normalized aliases and linked members reject locally", async () => {
  for (const entries of [
    [{ name: "a/../part.stl" }, { name: "normal.step" }],
    [{ name: "Models/a.stl" }, { name: "models/b.stl" }],
    [{ name: "Part.stl" }, { name: "Ｐａｒｔ.stl" }],
    [{ name: "linked.stl", attributes: 0xa1ff0000 }],
  ]) {
    await expect(inspectSelection([archive(entries)])).rejects.toMatchObject({ code: "unsafe_archive" });
  }
});

test("ZIP64 directory offsets are read without confusing legacy sentinels for file sizes", async () => {
  const bytes = Buffer.from(
    "UEsDBC0AAAAIALyyk11or5ok//////////8JABQAY2xpcC5zY2FkAQAQAAgAAAAAAAAACgAAAAAAAABL" +
      "Lk1K1TDUtAYAUEsBAi0DLQAAAAgAvLKTXWivmiT//////////wkAFAAAAAAAAAAAAIABAAAAAGNsaXAu" +
      "c2NhZAEAEAAIAAAAAAAAAAoAAAAAAAAAUEsGBiwAAAAAAAAALQAtAAAAAAAAAAAAAQAAAAAAAAABAAAA" +
      "AAAAAEsAAAAAAAAARQAAAAAAAABQSwYHAAAAAJAAAAAAAAAAAQAAAFBLBQYAAAAAAQABAEsAAABFAAAA" +
      "AAA=",
    "base64",
  );
  const original = new File([Uint8Array.from(bytes)], "source.zip");
  expect((await inspectSelection([original]))[0]).toEqual({
    name: "clip.scad",
    member: "clip.scad",
    size: 8,
    file: original,
  });
});

test.each([false, true])("streamed ZIP metadata keeps the member's original size (wide: %s)", async (wide) => {
  const original = archive([{ name: "shape.stl", deferred: true, wide }]);
  expect(await inspectSelection([original])).toEqual([
    { name: "shape.stl", member: "shape.stl", size: 4, file: original },
  ]);
  const damaged = Buffer.from(await original.arrayBuffer());
  damaged[damaged.indexOf("PK\x07\x08") + 4] = 0xff;
  await expect(inspectSelection([new File([damaged], "bad.zip")])).rejects.toMatchObject({ code: "invalid_archive" });
});

test("an interrupted device read is not reported as a corrupt or unsupported ZIP", async () => {
  const unplugged = archive([{ name: "shape.obj" }]);
  unplugged.slice = () => {
    throw new DOMException("removed volume", "NotReadableError");
  };
  await expect(inspectSelection([unplugged])).rejects.toMatchObject({ code: "unreadable_archive" });
});

test("ZIP entry limits include directories, and the limit on reviewed designs spans loose files and the archive", async () => {
  const folders = Array.from({ length: 96 }, (_, index) => ({ name: `folder-${index}/` }));
  const designs = Array.from({ length: 32 }, (_, index) => ({ name: `part-${index}.stl` }));
  const complete = archive([...folders, ...designs]);
  expect((await inspectSelection([complete])).map(({ name }) => name)).toEqual(designs.map(({ name }) => name));
  await expect(inspectSelection([file("loose.stl"), complete])).rejects.toMatchObject({ code: "design_count" });
  await expect(inspectSelection([archive([...folders, ...designs, { name: "one-more/" }])])).rejects.toMatchObject({
    code: "archive_limit",
  });
});

test("empty bundles, nested bundles and unfinished members invalidate the entire selection", async () => {
  for (const [members, code] of [
    [[{ name: "sub/" }], "empty_archive"],
    [[{ name: "shape.stl" }, { name: "nested.zip" }], "nested_archive"],
    [[{ name: "shape.stl" }, { name: "pending.part" }], "unfinished"],
    [[{ name: "shape.stl" }, { name: "shape.stl" }], "unsafe_archive"],
  ] as const) {
    await expect(inspectSelection([archive([...members])])).rejects.toMatchObject({ code });
  }
});
