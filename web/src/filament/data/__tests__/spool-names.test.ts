import { describe, expect, test } from "bun:test";
import { codesText, listedText, spoolName, spoolsTitle } from "../spool-names";

const polyterra = { brand: "Polymaker", name: "PolyTerra PLA" };

describe("how a spool is named", () => {
  test("a title names it by code, then its brand, filament and color in parentheses", () => {
    expect(spoolName("K7Q2M", polyterra, "Aqua Blue")).toBe("K7Q2M (Polymaker PolyTerra PLA Aqua Blue)");
  });

  test("leaves out what the spool doesn't know, and the parentheses when it knows nothing", () => {
    expect(spoolName("K7Q2M", null, "Aqua Blue")).toBe("K7Q2M (Aqua Blue)");
    expect(spoolName("K7Q2M", polyterra, null)).toBe("K7Q2M (Polymaker PolyTerra PLA)");
    expect(spoolName("K7Q2M", null, null)).toBe("K7Q2M");
  });

  test("several spools of one color share one name", () => {
    expect(spoolsTitle(["K7Q2M"], polyterra, "Aqua Blue")).toBe("spool K7Q2M (Polymaker PolyTerra PLA Aqua Blue)");
    expect(spoolsTitle(["K7Q2M", "B3XR9"], null, "Aqua Blue")).toBe("spools K7Q2M and B3XR9 (Aqua Blue)");
    expect(codesText(["K7Q2M", "B3XR9", "M2FZC"])).toBe("K7Q2M, B3XR9 and M2FZC");
  });

  test("a list puts the color first, then the code", () => {
    expect(listedText("Aqua Blue", "K7Q2M")).toBe("Aqua Blue · K7Q2M");
    expect(listedText(null, "K7Q2M")).toBe("Unknown color · K7Q2M");
  });
});
