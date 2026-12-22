// What an invoice import sends (#361): each kept line with one entry per spool, a bundle's spools by
// the colors chosen for them. The orders are invented.
import { describe, expect, test } from "bun:test";
import { nth } from "../../__tests__/items";
import { editedLines } from "../invoice/edits";
import { countedNames, purchaseLines, spoolNames } from "../invoice/purchase";
import { color, line, review } from "./invoice-fixtures";

const orange = { ...color, id: "asa-orange", filament: "ASA", color: "Prusa Orange" };
const black = { ...color, id: "asa-black", filament: "ASA", color: null };

const bundle = line({
  name: "ASA Color Bundle 5+1 FREE",
  quantity: 1,
  pack: 3,
  spools: 3,
  total: 60,
  gift: false,
  color: null,
  match: { kind: "bundle", candidates: [orange, black] },
});
const uncounted = line({ name: "Starter Bundle", pack: null, spools: null, match: { kind: "bundle", candidates: [] } });
const gift = line({ name: "PLA Basic", quantity: 1, pack: 1, spools: 1, total: 0, gift: true, color: null });
const nozzle = nth(review.lines, 2);

describe("The lines an import sends", () => {
  const purchase = { ...review, lines: [bundle, uncounted, gift, nozzle] };
  // A bundle's first spool is orange and its second black; its third is left to be chosen. The
  // nozzle is turned on as one spool to be chosen.
  const edits = { 0: { colors: { 0: orange, 1: black } }, 3: { filament: true } };
  const lines = editedLines(purchase, edits);

  test("give each spool its color or its likely ones, and leave out what adds none", () => {
    expect(purchaseLines(lines, edits)).toEqual([
      {
        name: "ASA Color Bundle 5+1 FREE",
        total: 60,
        gift: false,
        bought_as: "refill",
        net_grams: 1000,
        spools: [{ color_id: "asa-orange" }, { color_id: "asa-black" }, { candidates: ["asa-orange", "asa-black"] }],
      },
      {
        name: "PLA Basic",
        total: 0,
        gift: true,
        bought_as: "refill",
        net_grams: 1000,
        spools: [{ color_id: "bambu-jade" }],
      },
      {
        name: "Brass nozzle",
        total: 24,
        gift: false,
        bought_as: null,
        net_grams: null,
        spools: [{ candidates: [] }, { candidates: [] }],
      },
    ]);
  });

  test("count the spools by name, first seen first", () => {
    expect(countedNames(spoolNames(lines, edits))).toEqual([
      "1 × ASA · Prusa Orange",
      "1 × ASA",
      "3 × To be chosen",
      "1 × PLA Basic · Jade White",
    ]);
  });

  test("leave out a line turned off", () => {
    const off = { 0: { filament: false } };
    expect(purchaseLines(editedLines(review, off), off).map((kept) => kept.name)).toEqual(["PLA Matte · Ocean Blue"]);
  });
});
