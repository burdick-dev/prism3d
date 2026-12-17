import { describe, expect, test } from "bun:test";
import { polyterra } from "../../__tests__/fixtures";
import type { RfidTag } from "../../data/rfid-tags";
import { amount, blank, request, withBoughtAs, withSize } from "../form";

const black = polyterra.filament.colors[0];
if (!black) throw new Error("the fixture has a color");

describe("the Add a spool form", () => {
  test("reads a weight or price as typed, with its unit or thousands commas", () => {
    expect(amount("1000 g", "g")).toBe(1000);
    expect(amount("1,000", "g")).toBe(1000);
    expect(amount("$24.99", "$")).toBe(24.99);
    expect(amount("  ", "$")).toBeNull();
  });

  test("choosing a size makes its weight the starting weight, and a refill size is bought as a refill", () => {
    const [spool] = black.sizes;
    if (!spool) throw new Error("the fixture has a size");
    const color = { ...black, sizes: [spool, { ...spool, weight: 750, refill: true, empty_spool_weight: null }] };
    const refill = withSize(blank(color), color, 1);
    expect(refill).toMatchObject({ size: 1, starting: "750 g", boughtAs: "refill" });
    expect(withSize(refill, color, 0)).toMatchObject({ size: 0, starting: "1000 g", boughtAs: "refill" });
    expect(withSize(refill, color, 5)).toBe(refill);
  });

  test("sends the size sold the way the spool was bought, or none", () => {
    const [spool] = black.sizes;
    if (!spool) throw new Error("the fixture has a size");
    const color = { ...black, sizes: [spool, { ...spool, refill: true, empty_spool_weight: null }] };
    const refill = withBoughtAs(blank(color), color, "refill");
    expect(refill.size).toBe(1);
    expect(request(refill, color)).toMatchObject({ ok: true, body: { size: { weight: 1000, refill: true } } });
    const spoolOnly = { ...black, sizes: [spool] };
    const sent = request(withBoughtAs(blank(spoolOnly), spoolOnly, "refill"), spoolOnly);
    if (!sent.ok) throw new Error(`refused: ${sent.error}`);
    expect("size" in sent.body).toBe(false);
  });

  test("refuses a number it would otherwise misread", () => {
    for (const typed of ["-500", "1e3", "abc", "10 kg"]) expect(amount(typed, "g")).toBeNaN();
    expect(request({ ...blank(black), starting: "-500" }, black)).toEqual({
      ok: false,
      error: "Enter the starting weight in grams.",
    });
    expect(request({ ...blank(black), price: "about twenty" }, black)).toEqual({
      ok: false,
      error: "Enter the price as a number, such as 24.99.",
    });
  });

  test("refuses a count that is not a whole number, 1 or more", () => {
    for (const count of ["0", "1.5", "many", ""]) {
      expect(request({ ...blank(black), count }, black)).toEqual({
        ok: false,
        error: "How many must be a whole number, 1 or more.",
      });
    }
    expect(request({ ...blank(black), count: "3" }, black)).toMatchObject({ ok: true, body: { count: 3 } });
  });

  test("sends one spool for a printer's slot, whatever the count says", () => {
    const rfid: RfidTag = { kind: "bambu", value: "04A1B2C3", printer: "h3c" };
    expect(request({ ...blank(black), count: "5", rfid }, black)).toMatchObject({
      ok: true,
      body: { count: 1, rfid_tag: rfid },
    });
  });

  test("keeps what is left to more than 0 and up to the starting weight", () => {
    const refused = {
      ok: false as const,
      error: "Enter what is left in grams, more than 0 and up to the starting weight.",
    };
    for (const remaining of ["0", "1001 g", "lots"]) {
      expect(request({ ...blank(black), starting: "1000 g", remaining }, black)).toEqual(refused);
    }
    expect(request({ ...blank(black), starting: "1000 g", remaining: "250 g" }, black)).toMatchObject({
      ok: true,
      body: { remaining_weight_grams: 250 },
    });
  });

  test("sends a price with its currency, and leaves out what the form leaves blank", () => {
    const priced = request({ ...blank(black), price: "$24.99" }, black);
    expect(priced).toMatchObject({ ok: true, body: { price: 24.99, currency: "USD" } });
    const plain = request(blank(black), black);
    if (!plain.ok) throw new Error(`refused: ${plain.error}`);
    for (const key of ["price", "currency", "remaining_weight_grams", "rfid_tag", "place"]) {
      expect(key in plain.body).toBe(false);
    }
  });
});
