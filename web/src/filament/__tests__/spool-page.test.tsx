import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { Spool } from "../data/spools";
import { spool12 } from "./spool-fixtures";

function open(spool: Spool | null) {
  window.history.replaceState(null, "", "/filament/spools/12");
  fakeApi({ "GET /api/filament/spools/12": spool ? { body: spool } : { status: 404 } });
  render(<FilamentApp />);
}

const terms = (region: HTMLElement) =>
  within(region)
    .getAllByRole("term")
    .map((term) => `${term.textContent}: ${term.nextSibling?.textContent}`);

describe("one spool", () => {
  test("shows the spool's colour, what is left of it, where it is and what it cost", async () => {
    open(spool12);

    expect(await screen.findByRole("heading", { level: 1, name: "Aqua Blue" })).toBeTruthy();
    expect(screen.getByText("Spool #12")).toBeTruthy();
    expect(screen.getByText("In a printer")).toBeTruthy();
    expect(screen.getByText("Polymaker PolyTerra PLA · PLA · 1.75 mm · #5EBDDB · TD 1.5")).toBeTruthy();

    const weight = screen.getByRole("region", { name: "Weight" });
    expect(within(weight).getByText("640 g").parentElement?.textContent).toBe("640 g left of 1,000 g · 64%");
    expect(terms(weight)).toEqual(["Net when new: 1,000 g", "Empty spool: 145 g", "Used: 360 g", "Length left: 202 m"]);

    expect(within(screen.getByRole("region", { name: "Where it is" })).getByText("H2D Workshop")).toBeTruthy();
    const details = screen.getByRole("region", { name: "Details" });
    expect(terms(details)).toEqual([
      "Bought: 1 Dec 2026",
      "Bought as: Spool",
      "Seller: Polymaker",
      "Price: $24.99",
      "Cost per kg: $24.99",
      "Value left: $15.99",
      "Lot: PM2411-07",
    ]);
    expect(within(details).getByText("Strings a little above 220 °C.")).toBeTruthy();

    const history = within(screen.getByRole("region", { name: "History" })).getAllByRole("listitem");
    expect(history.map((entry) => entry.textContent)).toEqual([
      "Weight 682 → 640 g10 Dec 2026",
      "Added from the catalogue1 Dec 2026 · 1,000 g spool · $24.99 from Polymaker",
    ]);
  });

  test("a used-up spool says so", async () => {
    open({ ...spool12, remaining_grams: 0, archived_at: "2026-12-10T12:00:00Z", archive_reason: null });

    expect(await screen.findByText("Used up", { selector: ".status-pill" })).toBeTruthy();
    expect(screen.getByText("Used up on 10 Dec 2026")).toBeTruthy();
    expect(within(screen.getByRole("region", { name: "Where it is" })).getByText("Nowhere: used up")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Update weight" })).toBeNull();
    expect(screen.queryByRole("form", { name: "Update weight" })).toBeNull();
  });

  test("an unknown number is not found", async () => {
    open(null);

    expect(await screen.findByRole("heading", { level: 1, name: "Spool not found" })).toBeTruthy();
    expect(screen.getByText("No spool has the number 12.")).toBeTruthy();
  });
});
