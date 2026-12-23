import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../../__tests__/as-admin";
import { fakeApi } from "../../../__tests__/fake-api";
import { printer } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import type { Slot } from "../../data/printers";
import { PrinterCard } from "../printer-card";

export const slot: Slot = { index: 3, loaded: true, material: "PLA", color: "#F8F81C", unit: 0 };
export const place = { code: "place-a", name: "H2D Workshop A", position: 3 };
export const review = "8c462eb3-0f9f-4582-b37a-ef117b6e5e8d";

export const listed = (code: string, name: string, hex: string, material = "PLA") => ({
  filament: { brand: "Bambu Lab", name, material },
  spools: [{ code, color: { name: "Color", hex, hexes: [] }, place: { kind: "shelf" }, remaining_grams: 800 }],
});

export const spools = {
  groups: [
    listed("YEL01", "PLA Basic", "#F5F020"),
    listed("BLU01", "PLA Basic", "#1F4FBF"),
    listed("PET01", "PETG HF", "#F8F81C", "PETG"),
  ],
};

export async function open(routes: Parameters<typeof fakeApi>[0] = {}) {
  const api = fakeApi({
    "GET /api/filament/printer-slot": {
      body: { spool: null, placed: null, color: null, place, placement_review: review },
    },
    "GET /api/filament/spools": { body: spools },
    "PUT /api/filament/spools/YEL01/place": { body: {} },
    ...routes,
  });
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
  const details = within(screen.getByRole("region", { name: "Filament in Slot 3 · AMS 1" }));
  await user.click(await details.findByRole("button", { name: "Assign a spool…" }));
  return { api, user, dialog: within(await screen.findByRole("dialog")) };
}
