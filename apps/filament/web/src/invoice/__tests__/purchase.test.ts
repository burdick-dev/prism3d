import { expect, test } from "bun:test";
import { countFrom, quantityDraft, spoolsUpTo } from "../count";
import { type Edits, editedLines, spoolsOf, totalOf, withCount } from "../edits";
import { shared } from "../money";
import { confirmedImport, countedNames, purchaseContents } from "../purchase";
import { black, bundle, jade, line, nozzle, ocean, orange, review, starter, unmatched } from "./samples";

test("an import carries only included, counted lines, with one color or candidate list per spool", () => {
  const gift = line({ quantity: 1, pack: 1, spools: 1, total: 0, gift: true, color: null });
  const invoice = { ...review, lines: [bundle, starter, gift, nozzle, unmatched] };
  const edits: Edits = {
    0: { pack: 3, colors: { 0: orange, 1: black } },
    3: { filament: true },
    4: { filament: false },
  };
  const contents = purchaseContents(editedLines(invoice, edits), edits);
  expect(contents.lines).toEqual([
    {
      name: "Prusament ASA Color Bundle 5+1 FREE",
      total: 154.99,
      gift: false,
      bought_as: "spool",
      net_grams: null,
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

test("the summary counts names in first-seen order without pairing a name to the wrong code", () => {
  const invoice = { ...review, lines: [bundle, unmatched, line()] };
  const edits = { 0: { pack: 2, colors: { 0: orange } } };
  const { names } = purchaseContents(editedLines(invoice, edits), edits);
  expect(names).toEqual([
    "ASA · Prusa Orange",
    "To be chosen",
    "To be chosen",
    "PLA Basic · Jade White",
    "PLA Basic · Jade White",
    "PLA Basic · Jade White",
    "PLA Basic · Jade White",
  ]);
  expect(countedNames(names)).toEqual(["1 × ASA · Prusa Orange", "2 × To be chosen", "4 × PLA Basic · Jade White"]);
});

test("reducing then raising a bundle count does not restore dropped colors", () => {
  const reduced = withCount({ colors: { 0: orange, 2: black } }, 2, 1);
  const raised = withCount(reduced, 3, 1);
  expect(raised).toEqual({ pack: 3, colors: { 0: orange } });
});

test("an unchosen color retains suggestions, even after the reviewer affirms the line is filament", () => {
  const invoice = { ...review, lines: [unmatched] };
  const edits = { 0: { filament: true } };
  expect(purchaseContents(editedLines(invoice, edits), edits).lines[0]?.spools).toEqual([{ candidates: [ocean.id] }]);
});

test("exclusion outranks a previously chosen color and removes the line from the totals", () => {
  const edits = { 0: { color: jade, filament: false } };
  const lines = editedLines(review, edits);
  expect(lines[0]?.match).toEqual({ kind: "not_filament" });
  expect(spoolsOf(lines)).toBe(1);
  expect(totalOf(lines)).toBe(24);
});

test("multipack drafts require two positive whole numbers and at most 9,999 rolls", () => {
  expect(quantityDraft("2", "4999")).toEqual({ pack: 2, quantity: 4999 });
  expect(quantityDraft("2", "5000")).toBeNull();
  expect(quantityDraft("", "3")).toBeNull();
  expect(quantityDraft("1.5", "3")).toBeNull();
  expect(countFrom("0")).toBeNull();
  expect(spoolsUpTo(3, 3333)).toBe(9999);
});

test("the per-roll price rounds half a cent away from zero", () => {
  expect(shared(4.27, 2)).toBe(2.14);
  expect(shared(-4.27, 2)).toBe(-2.14);
  expect(shared(0.029, 2)).toBe(0.01);
});

test("large line totals divide without overflowing or losing integer precision", () => {
  expect(shared(1.2e21, 2)).toBe(6e20);
  expect(shared(1e308, 2)).toBe(5e307);
  expect(shared(27021597764222980, 3)).toBe(9007199254740994);
});

test("a save is only confirmed by a code and id for every requested spool", () => {
  expect(confirmedImport({ spools: [{ id: "one", code: "A1AAA" }] }, 1)).toBe(true);
  expect(confirmedImport({ spools: [{ id: "one", code: "A1AAA" }] }, 2)).toBe(false);
  expect(confirmedImport({ spools: [{ id: "one", code: 1 }] }, 1)).toBe(false);
  expect(confirmedImport(null, 1)).toBe(false);
});
