import { describe, expect, test } from "bun:test";
import { cotton, polyterra } from "../../catalog/__tests__/fixtures";
import type { RfidTag } from "../../data/rfid-tags";
import { amount, blank, fromSlot, request, withBoughtAs, withSize } from "../form";

const black = polyterra.filament.colors[0];
if (!black) throw new Error("the fixture has a color");

describe("new spool values", () => {
  test("reads weights and prices with units and grouping", () => {
    expect(amount("1000 g", "g")).toBe(1000);
    expect(amount("1,000", "g")).toBe(1000);
    expect(amount("$24.99", "$")).toBe(24.99);
    expect(amount("  ", "$")).toBeNull();
  });

  test("choosing a refill size sets its weight and how it was bought", () => {
    const [spool] = black.sizes;
    if (!spool) throw new Error("the fixture has a size");
    const color = { ...black, sizes: [spool, { ...spool, weight: 750, refill: true, empty_spool_weight: null }] };
    const refill = withSize(blank(color), color, 1);
    expect(refill).toMatchObject({ size: 1, starting: "750 g", boughtAs: "refill" });
    expect(withSize(refill, color, 0)).toMatchObject({ size: 0, starting: "1000 g", boughtAs: "refill" });
    expect(withSize(refill, color, 5)).toBe(refill);
  });

  test("sends the size sold the chosen way, or leaves it out when not sold that way", () => {
    const [spool] = black.sizes;
    if (!spool) throw new Error("the fixture has a size");
    const refill = withBoughtAs(blank(black), black, "refill");
    expect(refill.size).toBe(1);
    expect(request(refill, black)).toMatchObject({ ok: true, body: { size: { weight: 1000, refill: true } } });
    const spoolOnly = { ...black, sizes: [spool] };
    const sent = request(withBoughtAs(blank(spoolOnly), spoolOnly, "refill"), spoolOnly);
    if (!sent.ok) throw new Error("A refill should still be allowed");
    expect("size" in sent.body).toBe(false);
  });

  test("refuses misread decimals, invalid prices and non-whole counts", () => {
    for (const typed of ["-500", "1e3", "abc", "10 kg"]) expect(amount(typed, "g")).toBeNaN();
    expect(request({ ...blank(black), starting: "-500" }, black)).toMatchObject({ ok: false, field: "starting" });
    expect(request({ ...blank(black), price: "about twenty" }, black)).toMatchObject({ ok: false, field: "price" });
    for (const count of ["0", "1.5", "many", ""]) {
      expect(request({ ...blank(black), count }, black)).toMatchObject({ ok: false, field: "count" });
    }
    expect(request({ ...blank(black), count: "3" }, black)).toMatchObject({ ok: true, body: { count: 3 } });
  });

  test("a tagged slot uses one spool and defaults to a kilo if its color has no size", () => {
    const rfid: RfidTag = { kind: "bambu", value: "04A1B2C3", printer: "h3c" };
    const form = fromSlot(cotton, rfid, { code: "A8Q", position: 3 }, 30);
    expect(request({ ...form, count: "5" }, cotton)).toMatchObject({
      ok: true,
      body: {
        count: 1,
        starting_weight_grams: 1000,
        remaining_weight_grams: 300,
        rfid_tag: rfid,
        place: "A8Q",
        position: 3,
      },
    });
  });

  test("refuses what is left unless it is above zero and fits the starting weight", () => {
    for (const remaining of ["0", "1001 g", "lots"]) {
      expect(request({ ...blank(black), starting: "1000 g", remaining }, black)).toMatchObject({
        ok: false,
        field: "remaining",
      });
    }
    expect(request({ ...blank(black), remaining: "250 g" }, black)).toMatchObject({
      ok: true,
      body: { remaining_weight_grams: 250 },
    });
  });

  test("a supplied price has a currency and blank fields do not add data", () => {
    expect(request({ ...blank(black), price: "$24.99" }, black)).toMatchObject({
      ok: true,
      body: { price: 24.99, currency: "USD" },
    });
    const plain = request(blank(black), black);
    if (!plain.ok) throw new Error("The catalog default should save");
    for (const key of ["price", "currency", "remaining_weight_grams", "rfid_tag", "place"]) {
      expect(key in plain.body).toBe(false);
    }
  });
});
