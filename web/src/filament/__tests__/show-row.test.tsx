import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { noFilters, type SpoolFilters } from "../data/spool-filters";
import type { Counts } from "../data/spools";
import { ShowRow } from "../my-spools/show-row";

const counts: Counts = { spools: 6, in_printers: 2, drying: 1, running_low: 0, used_up: 3, on_order: 2 };

function row(narrow: boolean, filters: SpoolFilters = noFilters) {
  const picks: Partial<SpoolFilters>[] = [];
  render(<ShowRow counts={counts} filters={filters} narrow={narrow} change={(next) => picks.push(next)} />);
  const chips = () =>
    Array.from(screen.getByRole("group", { name: "Show" }).querySelectorAll("button"), (chip) => chip.textContent);
  return { picks, chips };
}

describe("the Show row", () => {
  test("names each choice with its count and leaves out a choice with none", () => {
    const { chips } = row(false);

    expect(chips()).toEqual(["Spools · 6", "In printers · 2", "In dryers · 1", "Used up · 3", "On order · 2"]);
  });

  test("on a phone it is shorter and leaves In printers and In dryers to the tiles", () => {
    const { chips } = row(true);

    expect(chips()).toEqual(["Spools 6", "Used up 3", "On order 2"]);
  });

  test("marks the choice in use and picks another", async () => {
    const user = userEvent.setup();
    const { picks } = row(false, { ...noFilters, in: "dryers" });

    expect(screen.getByRole("button", { name: "In dryers · 1" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("button", { name: "Spools · 6" }).getAttribute("aria-pressed")).toBe("false");
    await user.click(screen.getByRole("button", { name: "In printers · 2" }));
    await user.click(screen.getByRole("button", { name: "Used up · 3" }));
    await user.click(screen.getByRole("button", { name: "On order · 2" }));

    expect(picks).toEqual([
      { in: "printers", low: false, used: false, ordered: false },
      { used: true, ordered: false, low: false, in: null, place: null },
      { ordered: true, used: false, low: false, in: null, place: null },
    ]);
  });
});
