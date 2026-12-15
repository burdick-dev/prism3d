import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import { fakeApi } from "../../../__tests__/fake-api";
import { printer } from "../../__tests__/fixtures";
import type { Slot } from "../../data/printers";
import { PrinterCard } from "../printer-card";

/** What a Prusa printer reports: one external holder, empty because it cannot say. */
const prusa: Slot = {
  index: 1,
  loaded: false,
  material: null,
  color: null,
  external: true,
  unreported: true,
  holder: "external",
};
const place = { id: "place-p", name: "Core One External", position: null };

describe("a printer that cannot say whether its external holder has filament", () => {
  test("shows it empty until a spool is assigned", async () => {
    fakeApi({ "GET /api/filament/printer-slot": { body: { spool: null, placed: null, color: null, place } } });
    render(<PrinterCard printer={printer({ slots: [prusa] })} />);
    expect(await screen.findByRole("button", { name: /Empty/ })).toBeTruthy();
    expect(screen.queryByText("PLA")).toBeNull();
  });

  test("shows the spool put in its place, as loaded", async () => {
    const placed = {
      code: "YEL01",
      color_name: "Yellow",
      material: "PLA",
      hex: "#F5F020",
      remaining_weight_grams: 800,
    };
    fakeApi({ "GET /api/filament/printer-slot": { body: { spool: null, placed, color: null, place } } });
    render(<PrinterCard printer={printer({ slots: [prusa] })} />);
    expect(await screen.findByRole("button", { name: /PLA/ })).toBeTruthy();
  });

  test("stays a plain empty holder while the filament service has no place for it", async () => {
    fakeApi({ "GET /api/filament/printer-slot": { body: { spool: null, placed: null, color: null, place: null } } });
    render(<PrinterCard printer={printer({ slots: [prusa] })} />);
    expect((await screen.findByText("Empty")).closest("button")).toBeNull();
  });
});
