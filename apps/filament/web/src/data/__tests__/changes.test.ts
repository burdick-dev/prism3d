import { describe, expect, test } from "bun:test";
import { affected } from "../changes";

describe("what a change marks old", () => {
  test("a spool: its page, the lists it is on (On order too), places, the catalog's owned counts and the suggestions", () => {
    expect(affected("spools", ["K7Q2M"])).toEqual([
      ["spool", "K7Q2M"],
      ["shelf"],
      ["used up"],
      ["on order"],
      ["places"],
      ["place"],
      ["suggestions"],
      ["catalog"],
      ["unlinked slots"],
      ["untagged spools"],
      ["printer slot"],
    ]);
  });

  test("a place: its page, Places, and every spool, whose place shows on its row and page", () => {
    expect(affected("places", ["a"])).toEqual([
      ["place", "a"],
      ["places"],
      ["shelf"],
      ["spool"],
      ["dryer"],
      ["unlinked slots"],
      ["untagged spools"],
      ["printer slot"],
    ]);
  });

  test("a drying run: its spools' pages, the lists that count drying, and its dryer", () => {
    expect(affected("drying", ["K7Q2M", "B3XR9"])).toEqual([
      ["spool", "K7Q2M"],
      ["spool", "B3XR9"],
      ["shelf"],
      ["places"],
      ["place"],
      ["dryer"],
    ]);
  });

  test("an event that names no ids means any of its kind", () => {
    expect(affected("spools", null)[0]).toEqual(["spool"]);
    expect(affected("places", null)[0]).toEqual(["place"]);
    expect(affected("drying", null)[0]).toEqual(["spool"]);
  });

  test("a reusable spool type: the lists of them", () => {
    expect(affected("reusable", null)).toEqual([["reusable spools"]]);
  });
});
