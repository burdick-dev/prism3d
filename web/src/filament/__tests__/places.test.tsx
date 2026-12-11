import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { Places } from "../data/places";
import { DRYER, place, places, SHELF_A } from "./place-fixtures";

const PLACES = "/api/filament/places";

async function open(answer: Places = places, routes: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", "/filament/places");
  const api = fakeApi({
    [`GET ${PLACES}`]: { body: answer },
    "GET /api/filament/reusable-spools": {
      body: { reusable_spools: [{ id: "bambu", name: "Bambu reusable spool", empty_grams: 250 }] },
    },
    ...routes,
  });
  render(<FilamentApp />);
  await screen.findByRole("region", { name: "Shelf A" });
  return { api, user: userEvent.setup() };
}

const card = (name: string) => screen.getByRole("region", { name });

describe("Places", () => {
  test("storage shows its boxes and spools, a dryer and a printer show theirs", async () => {
    await open();

    const shelf = card("Shelf A");
    expect(within(shelf).getByText("2 spools · holds 12")).toBeTruthy();
    const box = within(shelf).getByRole("region", { name: "Shelf A › Dry box 1" });
    expect(within(box).getByText("1 of 4")).toBeTruthy();
    expect(within(box).getByText("3 free")).toBeTruthy();
    const black = within(shelf).getByRole("link", { name: /#4 Black/ });
    expect(black.getAttribute("href")).toBe("/filament/spools/4");
    expect(black.textContent).toContain("Panchroma Basic PLA · 95 g · running low");

    expect(within(card("Sunlu dryer")).getByText("Dryer · 1 spool · holds 2")).toBeTruthy();
    expect(within(card("Sunlu dryer")).getByText("Putting a spool in a dryer does not record drying.")).toBeTruthy();
    expect(within(card("H2D Workshop")).getByText("Bambu Lab H2D · 1 spool")).toBeTruthy();
    expect(within(card("Not placed")).getByText("No spools")).toBeTruthy();
    expect(within(card("Reusable spools")).getByText("Bambu reusable spool")).toBeTruthy();
  });

  test("a crowded place counts its spools by material and opens to list them", async () => {
    await open();

    const rack = card("Rack C");
    expect(within(rack).getByText("13 spools · 4 running low · holds 150")).toBeTruthy();
    expect(within(rack).queryByRole("link", { name: /#100/ })).toBeNull();
    const rows = within(rack)
      .getAllByRole("listitem")
      .map((row) => row.textContent);
    expect(rows).toEqual(["PLA9+1", "PETG4"]);
    expect(within(rack).getByRole("link", { name: "Open Rack C →" })).toBeTruthy();
  });

  test("a box in a crowded place keeps its name and Edit", async () => {
    const crowded = places.places.map((entry) =>
      entry.id === SHELF_A ? { ...entry, spools: places.places[2].spools } : entry,
    );
    const { user } = await open({ ...places, places: crowded });

    const box = within(card("Shelf A")).getByRole("region", { name: "Shelf A › Dry box 1" });
    expect(within(box).queryByRole("link", { name: /#13/ })).toBeNull();
    await user.click(within(box).getByRole("button", { name: "Edit" }));
    expect(screen.getByRole("dialog", { name: "Edit Dry box 1" })).toBeTruthy();
  });

  test("adding a place sends its name, kind, box and capacity, then shows it", async () => {
    const added = { ...places, places: [...places.places, place("new", "Shelf B")] };
    let reads = 0;
    const { api, user } = await open(places, {
      [`GET ${PLACES}`]: () => ({ body: reads++ ? added : places }),
      [`POST ${PLACES}`]: { status: 201, body: { id: "new" } },
    });

    await user.click(screen.getByRole("button", { name: "Add a place" }));
    const dialog = screen.getByRole("dialog", { name: "Add a place" });
    await user.type(within(dialog).getByLabelText("Name"), "Shelf B");
    await user.selectOptions(within(dialog).getByLabelText("Inside"), SHELF_A);
    await user.type(within(dialog).getByLabelText("Holds"), "6");
    await user.click(within(dialog).getByRole("button", { name: "Add place" }));

    expect(api.sent("POST", PLACES)[0]?.body).toEqual({
      name: "Shelf B",
      kind: "shelf",
      parent_id: SHELF_A,
      capacity: 6,
    });
    expect(await screen.findByRole("region", { name: "Shelf B" })).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  test("a place with spools in it is not deleted, and says why", async () => {
    const refusal = "Move its spools first. A place with spools in it is not deleted.";
    const { user } = await open(places, { [`DELETE ${PLACES}/${DRYER}`]: { status: 409, body: { error: refusal } } });

    await user.click(within(card("Sunlu dryer")).getByRole("button", { name: "Edit" }));
    const dialog = screen.getByRole("dialog", { name: "Edit Sunlu dryer" });
    await user.click(within(dialog).getByRole("button", { name: "Delete place" }));

    expect((await within(dialog).findByRole("alert")).textContent).toBe(refusal);
  });

  test("Edit order moves a place up and saves the new order", async () => {
    const { api, user } = await open(places, { [`PUT ${PLACES}/order`]: { status: 204 } });

    await user.click(screen.getByRole("button", { name: "Edit order" }));
    await user.click(screen.getByRole("button", { name: "Move Sunlu dryer up" }));
    await user.click(screen.getByRole("button", { name: "Save order" }));

    const ids = places.places.map((entry) => entry.id);
    expect(api.sent("PUT", `${PLACES}/order`)[0]?.body).toEqual({ ids: [ids[0], ids[3], ids[2]] });
  });
});
