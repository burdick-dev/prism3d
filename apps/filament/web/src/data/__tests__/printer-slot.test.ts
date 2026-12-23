import { describe, expect, test } from "bun:test";
import { slotPath } from "../printer-slot";

describe("where a slot is, as Add a spool names it", () => {
  test("an AMS slot reads its unit and slot, an external one reads as external", () => {
    expect(slotPath(new URLSearchParams("unit=AMS 1&slot=3"))).toBe("AMS 1 › Slot 3");
    expect(slotPath(new URLSearchParams("slot=2"))).toBe("Slot 2");
    expect(slotPath(new URLSearchParams("unit=AMS 1"))).toBe("AMS 1 › Slot ?");
    expect(slotPath(new URLSearchParams("external=1&unit=AMS 1&slot=3"))).toBe("External spool");
  });
});
