import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { SpoolPrint } from "../data/prints";
import type { Spool } from "../data/spools";
import { spool12 } from "./spool-fixtures";

function open(spool: Spool) {
  window.history.replaceState(null, "", "/filament/spools/K7Q2M");
  fakeApi({ "GET /api/filament/spools/K7Q2M": { body: spool } });
  render(<FilamentApp />);
}

const today = new Date().toISOString();
// Local times, so the day reads the same in every time zone.
const tenth = "2025-12-10T12:00:00";
const ninth = "2025-12-09T12:00:00";

function print(name: string, at: string, state: SpoolPrint["state"], grams: number | null, progress = 1): SpoolPrint {
  return { job_id: name, name, printer: "H2D Workshop", at, state, progress, grams };
}

const listed = async () => {
  const panel = await screen.findByRole("region", { name: "Recent prints" });
  return within(panel)
    .getAllByRole("listitem")
    .map((row) => row.textContent);
};

const tagged = [
  print("Cable chain bracket v3 — plate 2", today, "printing", 42, 0.3),
  print("Cable chain bracket v3 — plate 1", today, "finished", 118),
  print("Benchy", tenth, "failed", 6, 0.4),
  print("Filament swatch ×6", ninth, "stopped", 23, 0.62),
];

// A phone's layout, which leaves out the printer and lists three, is checked in Playwright
// (e2e/recent-prints.spec.ts), where the window has a real width.
describe("Recent prints on a spool's page", () => {
  test("a tagged spool shows the grams so far while printing, and for every end", async () => {
    open({ ...spool12, prints: tagged });

    expect(await listed()).toEqual([
      "Cable chain bracket v3 — plate 2H2D Workshop · today · printing42 g so far",
      "Cable chain bracket v3 — plate 1H2D Workshop · today118 g",
      "BenchyH2D Workshop · Dec 10 · failed at 40%6 g",
      "Filament swatch ×6H2D Workshop · Dec 9 · stopped at 62%23 g",
    ]);
  });

  test("a spool without a tag counts only a finished print", async () => {
    open({
      ...spool12,
      prints: [
        print("Cable chain bracket v3 — plate 2", today, "printing", null, 0.3),
        print("Cable chain bracket v3 — plate 1", today, "finished", 118),
        print("Benchy", tenth, "failed", null, 0.4),
      ],
    });

    expect(await listed()).toEqual([
      "Cable chain bracket v3 — plate 2H2D Workshop · today · printing · counted when it finishes—",
      "Cable chain bracket v3 — plate 1H2D Workshop · today118 g",
      "BenchyH2D Workshop · Dec 10 · failed at 40%Not measured",
    ]);
  });

  test("a spool that fed no print has no Recent prints", async () => {
    open(spool12);

    await screen.findByRole("heading", { level: 1, name: "Aqua Blue" });
    expect(screen.queryByRole("region", { name: "Recent prints" })).toBeNull();
  });
});
