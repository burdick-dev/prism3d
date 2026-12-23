import { describe, expect, test } from "bun:test";
import { screen, within } from "@testing-library/react";
import { listed, open, place, review, spools } from "./assign-dialog-open";
import { stock } from "./spool-api";

describe("assigning a spool to a slot without an RFID tag", () => {
  test("starts with the spools of the slot's material in a close color, and a search and one switch reach the rest", async () => {
    const { user, dialog } = await open();
    const codes = () => dialog.queryAllByRole<HTMLInputElement>("radio").map((radio) => radio.value);
    expect(await dialog.findAllByRole("radio")).toHaveLength(1);
    expect(codes()).toEqual(["YEL01"]);

    await user.click(dialog.getByRole("checkbox", { name: "Only PLA in a close color" }));
    expect(codes()).toHaveLength(3);
    await user.type(dialog.getByRole("searchbox", { name: "Search your spools" }), "petg");
    expect(codes()).toEqual(["PET01"]);
  });

  test("assigns the chosen spool to the slot's place and position, and closes", async () => {
    const { api, user, dialog } = await open();
    expect(dialog.getByRole("button", { name: "Assign" })).toHaveProperty("disabled", true);
    await user.click(await dialog.findByRole("radio"));
    await user.click(dialog.getByRole("button", { name: "Assign" }));

    const [move] = api.sent("PUT", "/api/filament/spools/YEL01/place");
    expect(move?.headers.get("X-Filament-Placement-Review")).toBe(review);
    expect(move?.body).toEqual({ place: "place-a", position: 3 });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  test("an unusable slot proof cannot turn assignment into an unconditional move", async () => {
    const { api, user, dialog } = await open({
      "GET /api/filament/printer-slot": { body: { spool: null, placed: null, place, placement_review: 3 } },
    });
    await user.click(await dialog.findByRole("radio"));
    await user.click(dialog.getByRole("button", { name: "Assign" }));

    await dialog.findByRole("alert");
    expect(api.sent("PUT", "/api/filament/spools/YEL01/place")).toEqual([]);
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
});

describe("after a slot assignment", () => {
  test("shows the spool it assigned once the dialog closes, with focus back on the slot", async () => {
    const { api, user, dialog } = await open({ "GET /api/filament/spools/YEL01": stock("YEL01", 800, "Yellow") });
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
    expect((await details.findByRole("link", { name: "Open spool →" })).getAttribute("href")).toBe(
      "/filament/spools/YEL01",
    );
    expect(document.activeElement).toBe(screen.getByRole("button", { expanded: true, name: /PLA/ }));
    expect(details.getByRole("button", { name: "Assign a different spool" })).toBeTruthy();
  });

  test("still shows the spool when the dialog was closed before the assignment finished", async () => {
    let finish: () => void = () => {};
    const slow = new Promise<{ body: object }>((resolve) => {
      finish = () => resolve({ body: {} });
    });
    const { api, user, dialog } = await open({
      "PUT /api/filament/spools/YEL01/place": () => slow,
      "GET /api/filament/spools/YEL01": stock("YEL01", 800, "Yellow"),
    });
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
    expect((await screen.findByRole("link", { name: "Open spool →" })).getAttribute("href")).toBe(
      "/filament/spools/YEL01",
    );
  });
});
