import { expect, test } from "bun:test";
import { nth } from "../../__tests__/items";
import { designAccept, inspectSelection } from "../data/import-selection";

function loose(name: string) {
  return new File(["solid clip\nendsolid clip\n"], name);
}

test("the picker offers exactly the grouped design types and ZIP, regardless of MIME type", async () => {
  const formats = "fcstd f3d scad sldprt sldasm ipt cad step stp iges igs stl obj ply 3mf".split(" ");
  const files = formats.map((suffix) => loose(`Bracket.${suffix.toUpperCase()}`));
  expect(designAccept.split(",").sort()).toEqual([...formats, "zip"].map((suffix) => `.${suffix}`).sort());
  const selected = await inspectSelection(files);
  expect(selected.map(({ name }) => name)).toEqual(files.map(({ name }) => name));
});

test("keeps both originals even when filenames and bytes match", async () => {
  const files = [loose("clip.stl"), loose("clip.stl")];
  const selected = await inspectSelection(files);
  expect(selected).toEqual(files.map((file) => ({ name: "clip.stl", size: 25, file })));
  expect(nth(selected, 0).file).toBe(nth(files, 0));
  expect(nth(selected, 1).file).toBe(nth(files, 1));
});

test("checks the count, not the original byte size", async () => {
  const large = loose("frame.step");
  Object.defineProperty(large, "size", { value: 2 ** 33 });
  const files = Array.from({ length: 31 }, (_, index) => loose(`part${index}.cad`));
  expect(nth(await inspectSelection([large, ...files]), 0).size).toBe(2 ** 33);
  await expect(inspectSelection([])).rejects.toThrow(/1.*32/);
  await expect(inspectSelection([...files, large, large])).rejects.toThrow(/32/);
});

test("rejects invalid names including over 255 UTF-8 bytes, not characters", async () => {
  const longest = `${"é".repeat(125)}.step`;
  expect(nth(await inspectSelection([loose(longest)]), 0).name).toBe(longest);
  for (const name of [
    `a${longest}`,
    ".3mf",
    ".clip.stl",
    "a/.stl",
    "a\\b.stl",
    "a:b.stl",
    " x.stl",
    "x.stl ",
    "x\n.stl",
  ]) {
    await expect(inspectSelection([loose(name)])).rejects.toThrow(/name/i);
  }
});

test("distinguishes empty and unfinished files from unsupported formats", async () => {
  await expect(inspectSelection([new File([], "a.zip")])).rejects.toThrow(/empty/i);
  for (const name of ["a.step.part", "b.zip.CRDOWNLOAD", "c.stl.download", "d.3mf.partial"]) {
    await expect(inspectSelection([loose(name)])).rejects.toThrow(/download/i);
  }
  for (const name of ["a", "note.txt", "clip.gcode", "preview.png"]) {
    await expect(inspectSelection([loose(name)])).rejects.toThrow(/CAD.*3MF/i);
  }
});
