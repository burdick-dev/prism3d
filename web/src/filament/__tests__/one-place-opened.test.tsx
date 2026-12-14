import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { type PlaceView, placeViewFrom } from "../data/place-view";
import type { Grid } from "../data/spots";
import { Opened } from "../places/one-place-parts";

const grid: Grid = { columns: 3, rows: 2 };

function opened(search: string, shelfGrid: Grid | null = grid) {
  const changes: Partial<PlaceView>[] = [];
  render(<Opened view={placeViewFrom(search)} groups={[]} grid={shelfGrid} change={(next) => changes.push(next)} />);
  return { changes, chip: () => screen.queryByRole("group", { name: "Only" })?.querySelector("button") ?? null };
}

describe("the Only chip", () => {
  test("names a spot, and goes back to Columns and rows", async () => {
    const { changes, chip } = opened("?view=every&spot=2-1");

    expect(chip()?.textContent).toBe("Column 2, row 1 ×");
    await userEvent.setup().click(chip() as HTMLElement);
    expect(changes).toEqual([{ spot: null, show: "spots" }]);
  });

  test("names the spools with no spot yet", () => {
    expect(opened("?view=every&spot=none").chip()?.textContent).toBe("No spot yet ×");
  });

  test("names a filament no longer in the place, and goes back to one row per filament", async () => {
    const { changes, chip } = opened("?view=every&filament=gone");

    expect(chip()?.textContent).toBe("A filament no longer here ×");
    await userEvent.setup().click(chip() as HTMLElement);
    expect(changes).toEqual([{ filament: null, show: "filaments" }]);
  });

  test("shows nothing for every spool, a spot it cannot read, or a place without columns", () => {
    expect(opened("?view=every").chip()).toBeNull();
    expect(opened("?view=every&spot=a-b").chip()).toBeNull();
    expect(opened("?view=every&spot=1-1", null).chip()).toBeNull();
  });
});
