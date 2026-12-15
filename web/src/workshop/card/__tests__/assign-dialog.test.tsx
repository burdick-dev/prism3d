import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { printer } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import type { Slot } from "../../data/printers";
import { PrinterCard } from "../printer-card";

const slot: Slot = { index: 3, loaded: true, material: "PLA", color: "#F8F81C", unit: 0 };
const place = { id: "place-a", name: "H2D Workshop A", position: 3 };

const listed = (code: string, name: string, hex: string, material = "PLA") => ({
  filament: { brand: "Bambu Lab", name, material },
  spools: [{ code, color: { name: "Color", hex, hexes: [] }, place: { kind: "shelf" }, remaining_grams: 800 }],
});

const spools = {
  groups: [
    listed("YEL01", "PLA Basic", "#F5F020"),
    listed("BLU01", "PLA Basic", "#1F4FBF"),
    listed("PET01", "PETG HF", "#F8F81C", "PETG"),
  ],
};

async function open(routes: Parameters<typeof fakeApi>[0] = {}) {
  const api = fakeApi({
    "GET /api/filament/printer-slot": { body: { spool: null, placed: null, color: null, place } },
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

describe("assigning a spool to a slot without an RFID tag", () => {
  test("starts with the spools of the slot's material in a close color, and a search and one switch reach the rest", async () => {
    const { user, dialog } = await open();
    const names = () => dialog.queryAllByRole("radio").map((radio) => radio.closest("label")?.textContent);
    expect(await dialog.findAllByRole("radio")).toHaveLength(1);
    expect(names()[0]).toContain("YEL01");

    await user.click(dialog.getByRole("checkbox", { name: "Only PLA in a close color" }));
    expect(names()).toHaveLength(3);
    await user.type(dialog.getByRole("searchbox", { name: "Search your spools" }), "petg");
    expect(names()).toHaveLength(1);
    expect(names()[0]).toContain("PET01");
  });

  test("assigns the chosen spool to the slot's place and position, and closes", async () => {
    const { api, user, dialog } = await open();
    expect(dialog.getByRole("button", { name: "Assign" })).toHaveProperty("disabled", true);
    await user.click(await dialog.findByRole("radio"));
    await user.click(dialog.getByRole("button", { name: "Assign" }));

    expect(api.sent("PUT", "/api/filament/spools/YEL01/place")[0]?.body).toEqual({ place_id: "place-a", position: 3 });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  test("shows why a spool is refused and stays open", async () => {
    const { user, dialog } = await open({
      "PUT /api/filament/spools/YEL01/place": { status: 409, body: { error: "That spool is in use." } },
    });
    await user.click(await dialog.findByRole("radio"));
    await user.click(dialog.getByRole("button", { name: "Assign" }));
    expect((await dialog.findByRole("alert")).textContent).toBe("That spool is in use.");
    expect(dialog.getByRole("button", { name: "Assign" })).toHaveProperty("disabled", false);
  });

  test("says when your spools can't be read, and shows them after trying again", async () => {
    const { api, user, dialog } = await open({ "GET /api/filament/spools": { status: 500 } });
    expect(await dialog.findByText(/can't be read right now/)).toBeTruthy();
    api.route("GET /api/filament/spools", { body: spools });
    await user.click(dialog.getByRole("button", { name: "Try again" }));
    expect(await dialog.findByRole("radio")).toBeTruthy();
  });

  test("says when none match", async () => {
    const { dialog } = await open({
      "GET /api/filament/spools": { body: { groups: [listed("BLU01", "PLA Basic", "#1F4FBF")] } },
    });
    expect(await dialog.findByText(/None of your spools match/)).toBeTruthy();
  });

  test("assigns only a spool the list still shows", async () => {
    const { api, user, dialog } = await open();
    await user.click(await dialog.findByRole("radio"));
    expect(dialog.getByRole("button", { name: "Assign" })).toHaveProperty("disabled", false);
    await user.type(dialog.getByRole("searchbox", { name: "Search your spools" }), "zzz");
    expect(dialog.getByRole("button", { name: "Assign" })).toHaveProperty("disabled", true);
    await user.clear(dialog.getByRole("searchbox", { name: "Search your spools" }));
    await user.click(dialog.getByRole("checkbox"));
    await user.type(dialog.getByRole("searchbox", { name: "Search your spools" }), "petg");
    expect(dialog.getByRole("button", { name: "Assign" })).toHaveProperty("disabled", true);
    expect(api.sent("PUT", "/api/filament/spools/YEL01/place")).toEqual([]);
  });

  test("shows the spool it assigned once the dialog closes, with focus back on the slot", async () => {
    const { api, user, dialog } = await open();
    await user.click(await dialog.findByRole("radio"));
    api.route("GET /api/filament/printer-slot", {
      body: {
        spool: null,
        placed: { code: "YEL01", color_name: "Yellow", remaining_weight_grams: 800 },
        color: null,
        place,
      },
    });
    await user.click(dialog.getByRole("button", { name: "Assign" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    const details = within(await screen.findByRole("region", { name: "Filament in Slot 3 · AMS 1" }));
    expect(await details.findByText(/YEL01/)).toBeTruthy();
    expect(document.activeElement?.className).toContain("slot");
    expect(details.getByRole("button", { name: "Assign a different spool" })).toBeTruthy();
  });

  test("still shows the spool when the dialog was closed before the assignment finished", async () => {
    let finish: () => void = () => {};
    const slow = new Promise<{ body: object }>((resolve) => {
      finish = () => resolve({ body: {} });
    });
    const { api, user, dialog } = await open({ "PUT /api/filament/spools/YEL01/place": () => slow });
    await user.click(await dialog.findByRole("radio"));
    await user.click(dialog.getByRole("button", { name: "Assign" }));
    await user.click(dialog.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();

    api.route("GET /api/filament/printer-slot", {
      body: {
        spool: null,
        placed: { code: "YEL01", color_name: "Yellow", remaining_weight_grams: 800 },
        color: null,
        place,
      },
    });
    finish();
    // The details are read again, so they are looked up again rather than kept from before.
    expect(await screen.findByText(/YEL01/)).toBeTruthy();
  });
});
