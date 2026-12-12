import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { OnePlace } from "../data/places";
import type { Spool } from "../data/spools";
import { DRYER, places, RACK_C } from "./place-fixtures";
import { shelf, spool12 } from "./spool-fixtures";

const PATH = "/api/filament/spools/12";

async function openSpool(spool: Spool, routes: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", "/filament/spools/12");
  const api = fakeApi({ [`GET ${PATH}`]: { body: spool }, "GET /api/filament/places": { body: places }, ...routes });
  render(<FilamentApp />);
  await screen.findByRole("heading", { level: 1, name: "Aqua Blue" });
  return { api, user: userEvent.setup() };
}

const where = () => screen.getByRole("region", { name: "Where it is" });

describe("where a spool is", () => {
  test("a spool in a printer goes back to its storage with Return", async () => {
    const home: Spool = { ...spool12, place: { id: "a", name: "Shelf A", kind: "shelf", path: "Shelf A" } };
    const { api, user } = await openSpool(spool12, { [`POST ${PATH}/return`]: { body: home } });

    expect(within(where()).getByText("H2D Workshop")).toBeTruthy();
    expect(within(where()).getByText("Back to Shelf A when it comes out.")).toBeTruthy();
    await user.click(within(where()).getByRole("button", { name: "Return to Shelf A" }));

    expect(api.sent("POST", `${PATH}/return`)).toHaveLength(1);
    expect(within(where()).getByText("Shelf A")).toBeTruthy();
    expect(within(where()).queryByRole("button", { name: /Return/ })).toBeNull();
  });

  test("Move lists storage with its boxes, dryers and printers, and sends the one chosen", async () => {
    const dried: Spool = {
      ...spool12,
      place: { id: DRYER, name: "Sunlu dryer", kind: "dryer", path: "Sunlu dryer" },
    };
    const { api, user } = await openSpool(spool12, { [`PUT ${PATH}/place`]: { body: dried } });

    await user.click(within(where()).getByRole("button", { name: "Move" }));
    const dialog = screen.getByRole("dialog", { name: "Move #12 Aqua Blue" });
    const groups = within(dialog)
      .getAllByRole("group")
      .map((group) => within(group).getAllByRole("radio").length);
    expect(groups).toEqual([3, 1, 1, 1]);
    expect(within(dialog).getByRole("radio", { name: /Shelf A › Dry box 1\s*1 of 4/ })).toBeTruthy();
    await user.click(within(dialog).getByRole("radio", { name: /Sunlu dryer/ }));
    await user.click(within(dialog).getByRole("button", { name: "Move" }));

    expect(api.sent("PUT", `${PATH}/place`)[0]?.body).toEqual({ place_id: DRYER });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByText("Drying", { selector: ".status-pill" })).toBeTruthy();
  });

  test("a spool in no place says so and can only be moved", async () => {
    await openSpool({ ...spool12, place: null, home: null });

    expect(within(where()).getByText("Not placed yet")).toBeTruthy();
    expect(screen.getByText("Not placed")).toBeTruthy();
    expect(
      within(where())
        .getAllByRole("button")
        .map((button) => button.textContent),
    ).toEqual(["Move"]);
  });

  test("a spool taken out of every place can still go back to its storage", async () => {
    await openSpool({ ...spool12, place: null });

    expect(within(where()).getByText("Back to Shelf A when it comes out.")).toBeTruthy();
    expect(within(where()).getByRole("button", { name: "Return to Shelf A" })).toBeTruthy();
  });
});

const rack: OnePlace = {
  place: { id: RACK_C, name: "Rack C", kind: "shelf", path: "Rack C", capacity: 150, last_dried: null },
  shelf,
};

describe("One place", () => {
  test("counts what is in it, lists a row per filament, and a row opens its spools", async () => {
    window.history.replaceState(null, "", `/filament/places/${RACK_C}`);
    fakeApi({ [`GET /api/filament/places/${RACK_C}`]: { body: rack } });
    render(<FilamentApp />);
    await screen.findByRole("heading", { level: 1, name: "Rack C" });
    const user = userEvent.setup();

    expect(screen.getByText("3 spools · holds 150")).toBeTruthy();
    const counts = screen.getAllByRole("definition").map((count) => count.textContent);
    expect(counts).toEqual(["3", "2", "1.9 kg", "1"]);
    const rows = within(screen.getByRole("region", { name: "By filament" })).getAllByRole("button");
    expect(rows.map((row) => row.textContent)).toEqual([
      "Polymaker PolyTerra PLAPLA · 2 spools · 0.9 kg1 low›",
      "Prusament PETGPETG · 1 spool · 1.0 kg›",
    ]);

    await user.click(rows[1]);

    expect(window.location.search).toBe("?view=every&filament=prusa-petg");
    expect(screen.getByRole("link", { name: "Prusa Orange" })).toBeTruthy();
    expect(screen.queryByRole("link", { name: "Aqua Blue" })).toBeNull();
  });
});
