import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { printer } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import type { Slot } from "../../data/printers";
import { PrinterCard } from "../printer-card";

const slot: Slot = { index: 3, loaded: true, material: "PLA", color: "#FF6A13", unit: 0 };

async function open() {
  const user = userEvent.setup();
  render(
    <PrinterCard
      printer={printer({
        id: "printer-1",
        slots: [slot],
        details: { ...noDetails, units: [{ name: "AMS 1", humidity: null, temperature: null, id: 0 }] },
      })}
    />,
  );
  await user.click(screen.getByRole("button", { name: /PLA/ }));
  return { user, shown: within(screen.getByRole("region", { name: "Filament in Slot 3 · AMS 1" })) };
}

describe("assigning a spool to a slot without an RFID tag", () => {
  test("assigns one of your free spools, the slot's material first, to a slot without a tag", async () => {
    const spool = (code: string, kind: string | null, grams = 800) => ({
      code,
      color: { name: "Orange" },
      place: kind ? { kind } : null,
      remaining_grams: grams,
    });
    const api = fakeApi({
      "GET /api/filament/printer-slot": {
        body: { spool: null, placed: null, color: null, place: { id: "place-a", name: "H2D Workshop A", position: 3 } },
      },
      "GET /api/filament/spools": {
        body: {
          groups: [
            {
              filament: { brand: "Acme", name: "PETG Basic", material: "PETG" },
              spools: [spool("PETG1", "shelf")],
            },
            {
              filament: { brand: "Bambu Lab", name: "PLA Basic", material: "PLA" },
              spools: [spool("PLA01", "shelf"), spool("PLA02", "ams"), spool("PLA03", null, 0)],
            },
          ],
        },
      },
      "PUT /api/filament/spools/PLA01/place": { body: {} },
    });
    const { user, shown } = await open();
    const choice = (await shown.findByRole("combobox", { name: "Spool in this slot" })) as HTMLSelectElement;
    expect([...choice.options].map((option) => option.textContent)).toEqual([
      "Choose a spool",
      "Bambu Lab PLA Basic Orange · PLA01 · 800 g",
      "Acme PETG Basic Orange · PETG1 · 800 g",
    ]);
    await user.selectOptions(choice, "PLA01");
    await user.click(shown.getByRole("button", { name: "Assign" }));

    expect(api.sent("PUT", "/api/filament/spools/PLA01/place")[0]?.body).toEqual({ place_id: "place-a", position: 3 });
    expect(await shown.findByText(/PLA01/)).toBeTruthy();
    expect(shown.getByRole("link", { name: "Open spool →" }).getAttribute("href")).toBe("/filament/spools/PLA01");
  });

  test("says when your spools can't be read, and reads them again on request", async () => {
    const api = fakeApi({
      "GET /api/filament/printer-slot": {
        body: { spool: null, placed: null, color: null, place: { id: "place-a", name: "H2D Workshop A", position: 3 } },
      },
      "GET /api/filament/spools": { status: 500 },
    });
    const { user, shown } = await open();
    expect(await shown.findByText("Your spools can't be read right now.")).toBeTruthy();
    api.route("GET /api/filament/spools", {
      body: {
        groups: [
          {
            filament: { brand: "Bambu Lab", name: "PLA Basic", material: "PLA" },
            spools: [{ code: "PLA01", color: { name: "Orange" }, place: null, remaining_grams: 800 }],
          },
        ],
      },
    });
    await user.click(shown.getByRole("button", { name: "Try again" }));
    const choice = (await shown.findByRole("combobox", { name: "Spool in this slot" })) as HTMLSelectElement;
    expect([...choice.options].map((option) => option.textContent)).toContain(
      "Bambu Lab PLA Basic Orange · PLA01 · 800 g",
    );
  });

  test("shows why a spool is refused and keeps the slot as it was", async () => {
    fakeApi({
      "GET /api/filament/printer-slot": {
        body: { spool: null, placed: null, color: null, place: { id: "place-a", name: "H2D Workshop A", position: 3 } },
      },
      "GET /api/filament/spools": {
        body: {
          groups: [
            {
              filament: { brand: "Bambu Lab", name: "PLA Basic", material: "PLA" },
              spools: [{ code: "PLA01", color: { name: "Orange" }, place: { kind: "shelf" }, remaining_grams: 800 }],
            },
          ],
        },
      },
      "PUT /api/filament/spools/PLA01/place": { status: 409, body: { error: "That spool is in use." } },
    });
    const { user, shown } = await open();
    await user.selectOptions(await shown.findByRole("combobox", { name: "Spool in this slot" }), "PLA01");
    await user.click(shown.getByRole("button", { name: "Assign" }));
    expect((await shown.findByRole("alert")).textContent).toBe("That spool is in use.");
    expect(shown.getByRole("button", { name: "Assign" })).toHaveProperty("disabled", false);
  });
});
