import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import type { UsedUpSpool } from "../data/spool-changes";
import { noFilters } from "../data/spool-filters";
import { UsedUp } from "../my-spools/used-up";

const spool: UsedUpSpool = {
  id: "s9",
  code: "J9KDS",
  color: { id: "aqua", name: "Aqua Blue", hex: "5ebddb", hexes: [], transmission_distance: null },
  filament: { id: "p", brand: "Panchroma", name: "Basic PLA", material: "PLA", diameters: [1.75], drying: null },
  remaining_grams: 0,
  starting_grams: 1000,
  price: null,
  currency: null,
  archived_at: "2026-11-19T10:00:00Z",
  reason: null,
  seller: null,
  order_number: null,
};

describe("Used up", () => {
  test("on a phone, it says in fewer words that used-up spools are kept", () => {
    render(<UsedUp narrow spools={[spool]} error={null} filters={noFilters} />);

    expect(screen.getByText("Kept with their prints and what you paid.")).toBeTruthy();
  });

  test("on a wider window, it says so in full", () => {
    render(<UsedUp narrow={false} spools={[spool]} error={null} filters={noFilters} />);

    expect(screen.getByText("Used-up spools are kept with their prints and what you paid.")).toBeTruthy();
  });
});
