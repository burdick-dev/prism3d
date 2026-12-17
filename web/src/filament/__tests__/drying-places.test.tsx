import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { OnePlace, Places } from "../data/places";
import { CODES, DRYER, places, RACK_C } from "./place-fixtures";
import { shelf } from "./spool-fixtures";

const PLACES = "/api/filament/places";

const dried: Places = {
  ...places,
  places: places.places.map((place) =>
    place.id === DRYER ? { ...place, last_dried: new Date("2026-12-08T14:00").toISOString() } : place,
  ),
};

describe("Drying from Places", () => {
  test("a dryer's card says when it last dried and records drying for the spools in it", async () => {
    window.history.replaceState(null, "", "/filament/places");
    let answer = places;
    const api = fakeApi({
      [`GET ${PLACES}`]: () => ({ body: answer }),
      "GET /api/filament/spools": { body: shelf },
      "GET /api/filament/reusable-spools": { body: { reusable_spools: [] } },
      "POST /api/filament/drying": () => {
        answer = dried;
        return { status: 201, body: { id: "new" } };
      },
    });
    render(<FilamentApp />);
    const dryer = await screen.findByRole("region", { name: "Sunlu dryer" });
    const user = userEvent.setup();
    expect(within(dryer).getByText("Putting a spool in a dryer does not record drying.")).toBeTruthy();

    await user.click(within(dryer).getByRole("button", { name: "Record drying in Sunlu dryer" }));
    const dialog = await screen.findByRole("dialog", { name: "Record drying" });
    expect(within(dialog).getByText("Cherry Red").textContent).toBe("Cherry Red · M2FZC");
    expect(within(dialog).getByText("Panchroma Basic PLA · catalog 50 °C for 6 h")).toBeTruthy();
    await within(dialog).findByRole("option", { name: "Sunlu dryer" });
    await user.click(within(dialog).getByRole("button", { name: "Save drying" }));

    expect(api.sent("POST", "/api/filament/drying")[0]?.body).toMatchObject({ place_id: DRYER, spools: ["M2FZC"] });
    expect(
      await within(screen.getByRole("region", { name: "Sunlu dryer" })).findByText(
        "Dryer · 1 spool · last dried Dec 8",
      ),
    ).toBeTruthy();
  });

  test("a shelf's card has no Record drying", async () => {
    window.history.replaceState(null, "", "/filament/places");
    fakeApi({
      [`GET ${PLACES}`]: { body: places },
      "GET /api/filament/reusable-spools": { body: { reusable_spools: [] } },
    });
    render(<FilamentApp />);
    const shelfA = await screen.findByRole("region", { name: "Shelf A" });

    expect(within(shelfA).queryByRole("button", { name: /Record drying/ })).toBeNull();
  });
});

describe("Drying from One place", () => {
  const sunlu: OnePlace = {
    place: {
      id: DRYER,
      code: CODES[DRYER],
      name: "Sunlu dryer",
      kind: "dryer",
      path: "Sunlu dryer",
      columns: null,
      rows: null,
      dehumidifier: false,
      last_dried: null,
    },
    shelf,
  };

  test("a dryer's page says what it is, records drying for its spools, and shows the new date", async () => {
    window.history.replaceState(null, "", `/filament/places/${DRYER}`);
    let answer = sunlu;
    const api = fakeApi({
      [`GET ${PLACES}/${DRYER}`]: () => ({ body: answer }),
      [`GET ${PLACES}`]: { body: places },
      "GET /api/filament/spools": { body: shelf },
      "POST /api/filament/drying": () => {
        answer = { ...sunlu, place: { ...sunlu.place, last_dried: new Date("2026-12-08T14:00").toISOString() } };
        return { status: 201, body: { id: "new" } };
      },
    });
    render(<FilamentApp />);
    await screen.findByRole("heading", { level: 1, name: "Sunlu dryer" });
    const user = userEvent.setup();
    expect(screen.getByText("Dryer · 3 spools")).toBeTruthy();
    expect(screen.getByText("Putting a spool in a dryer does not record drying.")).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "Record drying" }));
    const dialog = await screen.findByRole("dialog", { name: "Record drying" });
    await within(dialog).findByRole("option", { name: "Sunlu dryer" });
    await user.click(within(dialog).getByRole("button", { name: "Save drying" }));

    expect(api.sent("POST", "/api/filament/drying")[0]?.body).toMatchObject({
      place_id: DRYER,
      spools: ["K7Q2M", "B3XR9", "M2FZC"],
    });
    expect(await screen.findByText("Dryer · 3 spools · last dried Dec 8")).toBeTruthy();
    expect(screen.getByRole("heading", { level: 1, name: "Sunlu dryer" })).toBeTruthy();
  });

  test("a shelf's page has no Record drying and no dryer note", async () => {
    window.history.replaceState(null, "", `/filament/places/${RACK_C}`);
    fakeApi({
      [`GET ${PLACES}/${RACK_C}`]: {
        body: {
          ...sunlu,
          place: {
            ...sunlu.place,
            id: RACK_C,
            code: CODES[RACK_C],
            name: "Rack C",
            path: "Rack C",
            kind: "shelf",
            columns: 1,
            rows: 1,
          },
        },
      },
    });
    render(<FilamentApp />);
    await screen.findByRole("heading", { level: 1, name: "Rack C" });

    expect(screen.getByText("Shelf · 3 spools")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Record drying" })).toBeNull();
    expect(screen.queryByText("Putting a spool in a dryer does not record drying.")).toBeNull();
  });
});
