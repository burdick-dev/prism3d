import { describe, expect, test } from "bun:test";
import { groups } from "../../my-spools/__tests__/fixtures";
import { openedOf, placeViewFrom } from "../place-view";
import { groupKey } from "../spools";

const grid = { columns: 3, rows: 2 };
const opened = (search: string, shelfGrid: typeof grid | null = grid) =>
  openedOf(placeViewFrom(search), groups, shelfGrid);

describe("what One place's list was narrowed to", () => {
  test("a filament by its name, going back to one row per filament", () => {
    const first = groups[0];
    if (!first?.filament) throw new Error("the fixture's first group has a filament");
    expect(opened(`?view=every&filament=${encodeURIComponent(groupKey(first))}`)).toEqual({
      name: `${first.filament.brand} ${first.filament.name}`,
      back: { filament: null, show: "filaments" },
    });
    expect(opened("?view=every&filament=gone")?.name).toBe("A filament no longer here");
  });

  test("a spot by its column and row, or the spools with no spot yet, going back to Columns and rows", () => {
    const back = { spot: null, show: "spots" as const };
    expect(opened("?view=every&spot=2-1")).toEqual({ name: "Column 2, row 1", back });
    expect(opened("?view=every&spot=none")).toEqual({ name: "No spot yet", back });
  });

  test("nothing for every spool, an unreadable spot, or a place without columns", () => {
    expect(opened("?view=every")).toBeNull();
    expect(opened("?view=every&spot=a-b")).toBeNull();
    expect(opened("?view=every&spot=1-1", null)).toBeNull();
  });
});
