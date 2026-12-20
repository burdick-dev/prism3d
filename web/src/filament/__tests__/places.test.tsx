import { afterEach, describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { PlaceCard, Places } from "../data/places";
import { AMS, at, CABINET, chip, DETACHED, DRYER, place, places, RACK_C, RIGHT, SHELF_A } from "./place-fixtures";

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

/** Places with one place changed. */
const changed = (id: string, more: Partial<PlaceCard>): Places => ({
  ...places,
  places: places.places.map((entry) => (entry.code === id ? { ...entry, ...more } : entry)),
});

/** A phone-width window, for as long as a test needs it. */
const realMatchMedia = window.matchMedia;
function phone() {
  window.matchMedia = ((query: string) => ({
    matches: true,
    media: query,
    addEventListener() {},
    removeEventListener() {},
  })) as unknown as typeof window.matchMedia;
}
afterEach(() => {
  window.matchMedia = realMatchMedia;
});

const card = (name: string) => screen.getByRole("region", { name });
const spot = (place: string, name: string) => within(card(place)).getByRole("region", { name });

describe("Places", () => {
  test("a shelf draws its columns and rows, with empty spots and the spools with no spot yet", async () => {
    await open();

    const shelf = card("Shelf A");
    expect(within(shelf).getByText("Shelf · 3 columns × 2 rows · 4 spools")).toBeTruthy();
    const black = within(spot("Shelf A", "Column 1, row 1")).getByRole("link", { name: /Black · D4GKR/ });
    expect(black.getAttribute("href")).toBe("/filament/spools/D4GKR");
    expect(black.textContent).toContain("Panchroma Basic PLA · 95 g · running low");
    expect(within(spot("Shelf A", "Column 1, row 1")).getByText("Col 1 · Row 1")).toBeTruthy();
    expect(within(spot("Shelf A", "Column 2, row 2")).getByRole("link", { name: /Jade White · E5NHT/ })).toBeTruthy();
    expect(within(spot("Shelf A", "Column 3, row 1")).getByText("Empty")).toBeTruthy();
    expect(within(spot("Shelf A", "Column 3, row 2")).getByText("Empty")).toBeTruthy();
    expect(within(spot("Shelf A", "No spot yet")).getByRole("link", { name: /Galaxy Black · X3CPV/ })).toBeTruthy();
  });

  test("a cabinet with one column names its rows and describes the dehumidifier without claiming a live state", async () => {
    await open();

    const cabinet = card("Dry cabinet");
    expect(within(cabinet).getByText("Cabinet · 2 rows · has a dehumidifier · 1 spool")).toBeTruthy();
    expect(within(spot("Dry cabinet", "Row 1")).getByText("Row 1")).toBeTruthy();
    expect(within(spot("Dry cabinet", "Row 1")).getByRole("link", { name: /Charcoal · P5TGH/ })).toBeTruthy();
    expect(within(spot("Dry cabinet", "Row 2")).getByText("Empty")).toBeTruthy();
    expect(within(cabinet).queryByRole("region", { name: "No spot yet" })).toBeNull();
  });

  test("a place with one spot shows only its spools", async () => {
    await open(
      changed(SHELF_A, { columns: 1, rows: 1, spools: [chip("D4GKR", "Black", at(1, 1)), chip("X3CPV", "Galaxy")] }),
    );

    const shelf = card("Shelf A");
    expect(within(shelf).getByText("Shelf · 2 spools")).toBeTruthy();
    expect(within(shelf).getAllByRole("link", { name: / · [A-Z2-9]{5}/ })).toHaveLength(2);
    expect(within(shelf).queryByRole("region")).toBeNull();
  });

  test("a crowded shelf without a grid suggests searching, not opening columns and rows", async () => {
    await open(changed(RACK_C, { columns: 1, rows: 1 }));

    const rack = within(card("Rack C"));
    expect(rack.getByText("Too many to list here. Open the place to search and filter its spools.")).toBeTruthy();
    expect(rack.queryByText(/columns and rows/)).toBeNull();
  });

  test("a place with too many spools counts them by material and opens to show them", async () => {
    await open();

    const rack = card("Rack C");
    expect(within(rack).getByText("Shelf · 4 columns × 6 rows · 13 spools · 4 running low")).toBeTruthy();
    expect(within(rack).queryByRole("link", { name: /CRWDA/ })).toBeNull();
    const rows = within(rack)
      .getAllByRole("listitem")
      .map((row) => row.textContent);
    expect(rows).toEqual(["PLA9+1›", "PETG4›"]);
    // A material opens the place with only that material.
    expect(within(rack).getByRole("link", { name: "PLA in Rack C: 9" }).getAttribute("href")).toMatch(
      /^\/filament\/places\/[^?]+\?material=PLA$/,
    );
    expect(
      within(rack).getByText(
        "Too big to show here. Open the place to see its columns and rows, or to search and filter its spools.",
      ),
    ).toBeTruthy();
    expect(within(rack).getByRole("link", { name: "Open Rack C →" })).toBeTruthy();
  });

  test("Other opens the place's spools with no filament, not a material called Other", async () => {
    const unknown = { filament: null };
    await open(
      changed(SHELF_A, { columns: 4, spools: [chip("OTHRA", "Gray", unknown), chip("OTHRB", "Red", unknown)] }),
    );

    const other = within(card("Shelf A")).getByRole("link", { name: "Other in Shelf A: 2" });
    expect(other.getAttribute("href")).toEndWith("?view=every&filament=unknown");
  });

  test("a place wider than three columns is shown by material", async () => {
    await open(changed(SHELF_A, { columns: 4 }));

    const shelf = card("Shelf A");
    expect(within(shelf).queryByRole("region")).toBeNull();
    expect(
      within(shelf).getByText(
        "Too big to show here. Open the place to see its columns and rows, or to search and filter its spools.",
      ),
    ).toBeTruthy();
    expect(within(shelf).getByRole("link", { name: "Open Shelf A →" })).toBeTruthy();
  });

  test("on a phone a place wider than two columns is shown by material, and a cabinet is still drawn", async () => {
    phone();
    await open();

    expect(within(card("Shelf A")).queryByRole("region")).toBeNull();
    expect(within(card("Shelf A")).getByText(/^Too big to show here/)).toBeTruthy();
    expect(within(card("Dry cabinet")).getByRole("region", { name: "Row 1" })).toBeTruthy();
  });
});

describe("Places' other cards", () => {
  test("a dryer lists its spools", async () => {
    await open();

    expect(within(card("Sunlu dryer")).getByText("Dryer · 1 spool")).toBeTruthy();
    expect(within(card("Sunlu dryer")).getByText("Putting a spool in a dryer does not record drying.")).toBeTruthy();
    // The reusable spools load on their own request, after the places.
    expect(await within(card("Reusable spools")).findByText("Bambu reusable spool")).toBeTruthy();
  });
});

describe("Printers on Places", () => {
  test("a printer shows each AMS position and each external holder, with its spools or Empty", async () => {
    await open();

    const printer = card("H2D Workshop");
    expect(within(printer).getByText("Bambu Lab H2D · 3 spools")).toBeTruthy();
    const ams = within(printer).getByRole("region", { name: "H2D Workshop A" });
    expect(within(ams).getByText("AMS 2 Pro")).toBeTruthy();
    expect(within(ams).getByRole("link", { name: "H2D Workshop A" }).getAttribute("href")).toBe(
      `/filament/places/${AMS}`,
    );
    const position = (n: number) => within(ams).getByRole("region", { name: `H2D Workshop A, position ${n}` });
    expect(within(position(1)).getByText("Bambu Green").textContent).toBe("Bambu Green · C3MWP");
    expect(within(position(2)).getByText("Aqua Blue").textContent).toBe("Aqua Blue · K7Q2M");
    expect(within(position(3)).getByText("Empty")).toBeTruthy();
    expect(within(position(4)).getByText("Empty")).toBeTruthy();
    const holder = (label: string) => within(printer).getByRole("region", { name: `H2D Workshop ${label}` });
    expect(within(holder("External left")).getByText("Empty")).toBeTruthy();
    expect(within(holder("External right")).getByText("White").textContent).toBe("White · R7YDQ");
    const opens = within(holder("External left")).getByRole("link", { name: "External left" });
    expect(opens.getAttribute("href")).toMatch(/^\/filament\/places\/.+/);
  });

  test("an AMS no printer reports keeps its spools in its own card, and can be renamed", async () => {
    const renamed = changed(DETACHED, { name: "Spare AMS" });
    let reads = 0;
    const { api, user } = await open(places, {
      [`GET ${PLACES}`]: () => ({ body: reads++ ? renamed : places }),
      [`PATCH ${PLACES}/${DETACHED}`]: { body: { code: DETACHED } },
    });

    const unplugged = card("H2D Workshop B");
    expect(within(unplugged).getByText("AMS HT · not attached · last on H2D Workshop")).toBeTruthy();
    expect(within(unplugged).getByRole("region", { name: "H2D Workshop B, position 1" })).toBeTruthy();
    await user.click(within(unplugged).getByRole("button", { name: "Rename H2D Workshop B" }));
    const dialog = screen.getByRole("dialog", { name: "Rename H2D Workshop B" });
    expect(within(dialog).queryByLabelText("Rows")).toBeNull();
    await user.clear(within(dialog).getByLabelText("Name"));
    await user.type(within(dialog).getByLabelText("Name"), "Spare AMS");
    await user.click(within(dialog).getByRole("button", { name: "Save" }));

    expect(api.sent("PATCH", `${PLACES}/${DETACHED}`)[0]?.body).toEqual({ name: "Spare AMS" });
    expect(await screen.findByRole("region", { name: "Spare AMS" })).toBeTruthy();
  });

  test("an external holder whose printer was removed keeps its spools in its own card, with nothing to rename", async () => {
    await open(changed(RIGHT, { printer: null }));

    const removed = card("H2D Workshop External right");
    expect(within(removed).getByText("External holder · printer removed")).toBeTruthy();
    expect(within(removed).getByText("White")).toBeTruthy();
    expect(within(removed).getByRole("link", { name: "H2D Workshop External right" }).getAttribute("href")).toBe(
      `/filament/places/${RIGHT}`,
    );
    expect(within(removed).queryByRole("button", { name: /^Rename/ })).toBeNull();
  });

  test("on a laptop the printers column ends with what a printer records", async () => {
    await open();

    expect(
      screen.getByText(
        "Each AMS is a place of its own and keeps its spools when it is unplugged. A printer records only the " +
          "moves it sees: a spool it reads by its RFID tag is placed here by itself, and a spool taken out goes to " +
          "Holding.",
      ),
    ).toBeTruthy();
  });

  test("on a phone the printers come between Holding and Reusable spools, without the note", async () => {
    phone();
    await open();

    const cards = screen
      .getAllByRole("region")
      .map((region) => region.getAttribute("aria-label"))
      .filter((name) => ["Holding", "H2D Workshop", "H2D Workshop B", "Reusable spools"].includes(name ?? ""));
    expect(cards).toEqual(["Holding", "H2D Workshop", "H2D Workshop B", "Reusable spools"]);
    expect(screen.queryByText(/^Each AMS is a place of its own/)).toBeNull();
  });

  test("with no printers, storage takes the page alone", async () => {
    await open({ ...places, places: places.places.filter((entry) => entry.printer === null) });

    expect(screen.queryByRole("heading", { name: "Printers" })).toBeNull();
  });
});

describe("Opting in to columns and rows", () => {
  test("a shelf starts without a grid and needs only a name", async () => {
    const { api, user } = await open(places, { [`POST ${PLACES}`]: { status: 201, body: { code: "NW2" } } });
    await user.click(screen.getByRole("button", { name: "Add a place" }));
    const dialog = within(screen.getByRole("dialog"));
    expect(dialog.getByRole("checkbox", { name: "Divide into columns and rows", checked: false })).toBeTruthy();
    expect(dialog.queryByLabelText("Columns")).toBeNull();
    expect(dialog.queryByLabelText("Rows")).toBeNull();
    expect(dialog.queryByText(/bookcases/)).toBeNull();
    await user.type(dialog.getByLabelText("Name"), "Rack D");
    await user.click(dialog.getByRole("button", { name: "Add place" }));

    expect(api.sent("POST", PLACES)[0]?.body).toEqual({ name: "Rack D", kind: "shelf", columns: 1, rows: 1 });
  });

  test("editing a plain cabinet can turn a grid on without changing its dehumidifier", async () => {
    const path = `${PLACES}/${CABINET}`;
    const { api, user } = await open(changed(CABINET, { rows: 1 }), { [`PATCH ${path}`]: { body: { code: CABINET } } });
    await user.click(within(card("Dry cabinet")).getByRole("button", { name: "Edit" }));
    const dialog = within(screen.getByRole("dialog"));
    expect(dialog.queryByLabelText("Rows")).toBeNull();
    await user.click(dialog.getByRole("checkbox", { name: "Divide into columns and rows", checked: false }));
    await user.click(dialog.getByRole("button", { name: "Save" }));
    expect(api.sent("PATCH", path)[0]?.body).toEqual({ name: "Dry cabinet", columns: 2, rows: 2, dehumidifier: true });
  });
});

describe("Adding and editing places", () => {
  test("adding a cabinet sends its name, kind, columns, rows and dehumidifier, then shows it", async () => {
    const cabinet = place("new", "Bin", { kind: "cabinet", columns: 2, rows: 3, dehumidifier: true });
    const added = { ...places, places: [...places.places, cabinet] };
    let reads = 0;
    const { api, user } = await open(places, {
      [`GET ${PLACES}`]: () => ({ body: reads++ ? added : places }),
      [`POST ${PLACES}`]: { status: 201, body: { code: "NW2" } },
    });

    await user.click(screen.getByRole("button", { name: "Add a place" }));
    const dialog = screen.getByRole("dialog", { name: "Add a place" });
    expect(within(dialog).queryByRole("checkbox", { name: "It has a dehumidifier" })).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Cabinet" }));
    await user.type(within(dialog).getByLabelText("Name"), "Bin");
    expect(within(dialog).queryByLabelText("Columns")).toBeNull();
    await user.click(within(dialog).getByRole("checkbox", { name: "Divide into columns and rows" }));
    await user.clear(within(dialog).getByLabelText("Columns"));
    await user.type(within(dialog).getByLabelText("Columns"), "2");
    await user.clear(within(dialog).getByLabelText("Rows"));
    await user.type(within(dialog).getByLabelText("Rows"), "3");
    await user.click(within(dialog).getByRole("checkbox", { name: "It has a dehumidifier" }));
    await user.click(within(dialog).getByRole("button", { name: "Add place" }));

    expect(api.sent("POST", PLACES)[0]?.body).toEqual({
      name: "Bin",
      kind: "cabinet",
      columns: 2,
      rows: 3,
      dehumidifier: true,
    });
    expect(await screen.findByRole("region", { name: "Bin" })).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  test("adding a dryer asks for no columns or rows and sends none", async () => {
    const { api, user } = await open(places, { [`POST ${PLACES}`]: { status: 201, body: { code: "NW2" } } });

    await user.click(screen.getByRole("button", { name: "Add a place" }));
    const dialog = screen.getByRole("dialog", { name: "Add a place" });
    await user.click(within(dialog).getByRole("checkbox", { name: "Divide into columns and rows" }));
    await user.clear(within(dialog).getByLabelText("Rows"));
    await user.click(within(dialog).getByRole("button", { name: "Add place" }));
    expect(within(dialog).getByRole("alert").textContent).toContain("whole numbers");
    await user.click(within(dialog).getByRole("button", { name: "Dryer" }));
    expect(within(dialog).queryAllByRole("alert")).toHaveLength(0);
    expect(within(dialog).queryByRole("checkbox")).toBeNull();
    expect(within(dialog).queryByText(/columns/i)).toBeNull();
    expect(within(dialog).queryByLabelText("Columns")).toBeNull();
    expect(within(dialog).queryByLabelText("Rows")).toBeNull();
    await user.type(within(dialog).getByLabelText("Name"), "Oven");
    await user.click(within(dialog).getByRole("button", { name: "Add place" }));

    expect(api.sent("POST", PLACES)[0]?.body).toEqual({ name: "Oven", kind: "dryer" });
  });

  test("editing a cabinet keeps its dehumidifier", async () => {
    const { api, user } = await open(places, { [`PATCH ${PLACES}/${CABINET}`]: { body: { code: CABINET } } });

    await user.click(within(card("Dry cabinet")).getByRole("button", { name: "Edit" }));
    const dialog = screen.getByRole("dialog", { name: "Edit Dry cabinet" });
    expect(within(dialog).queryByRole("group", { name: "Kind" })).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Save" }));

    expect(api.sent("PATCH", `${PLACES}/${CABINET}`)[0]?.body).toEqual({
      name: "Dry cabinet",
      columns: 1,
      rows: 2,
      dehumidifier: true,
    });
  });

  test("Edit order moves a place up and saves the new order", async () => {
    const { api, user } = await open(places, { [`PUT ${PLACES}/order`]: { status: 204 } });

    await user.click(screen.getByRole("button", { name: "Edit order" }));
    await user.click(screen.getByRole("button", { name: "Move Sunlu dryer up" }));
    await user.click(screen.getByRole("button", { name: "Save order" }));

    const codes = places.places.map((entry) => entry.code);
    expect(api.sent("PUT", `${PLACES}/order`)[0]?.body).toEqual({ codes: [codes[0], codes[1], codes[3], codes[2]] });
  });
});

describe("What adding or editing a place refuses", () => {
  test("a grid needs more than one spot; turning it off ignores the draft", async () => {
    const path = `${PLACES}/${CABINET}`;
    const { api, user } = await open(places, { [`PATCH ${path}`]: { body: { code: CABINET } } });
    await user.click(within(card("Dry cabinet")).getByRole("button", { name: "Edit" }));
    const dialog = within(screen.getByRole("dialog"));
    await user.clear(dialog.getByLabelText("Rows"));
    await user.type(dialog.getByLabelText("Rows"), "1");
    await user.click(dialog.getByRole("button", { name: "Save" }));
    expect(dialog.getByRole("alert").textContent).toContain("at least two spots");
    await user.clear(dialog.getByLabelText("Rows"));
    await user.click(dialog.getByRole("checkbox", { name: "Divide into columns and rows" }));
    expect(dialog.queryByRole("alert")).toBeNull();
    expect(dialog.queryByLabelText("Rows")).toBeNull();
    await user.click(dialog.getByRole("button", { name: "Save" }));
    expect(api.sent("PATCH", path)[0]?.body).toEqual({ name: "Dry cabinet", columns: 1, rows: 1, dehumidifier: true });
  });

  test("turning a grid off keeps the server's shrink check and lets you restore the original dimensions", async () => {
    const refusal = "Move E5NHT first.";
    const path = `${PLACES}/${SHELF_A}`;
    const { api, user } = await open(places, { [`PATCH ${path}`]: { status: 409, body: { error: refusal } } });
    await user.click(within(card("Shelf A")).getByRole("button", { name: "Edit" }));
    const dialog = within(screen.getByRole("dialog"));
    const toggle = dialog.getByRole("checkbox", { name: "Divide into columns and rows", checked: true });
    await user.click(toggle);
    expect(dialog.queryByLabelText("Columns")).toBeNull();
    await user.click(dialog.getByRole("button", { name: "Save" }));
    expect((await dialog.findByRole("alert")).textContent).toBe(refusal);
    expect(api.sent("PATCH", path)[0]?.body).toEqual({ name: "Shelf A", columns: 1, rows: 1 });
    await user.click(toggle);
    expect(dialog.getByLabelText("Columns")).toBe(dialog.getByDisplayValue("3"));
    expect(dialog.getByLabelText("Rows")).toBe(dialog.getByDisplayValue("2"));
    expect(dialog.queryByRole("alert")).toBeNull();
  });

  test("a column count too long to be a whole number is refused before anything is sent", async () => {
    const { api, user } = await open(places);

    await user.click(screen.getByRole("button", { name: "Add a place" }));
    const dialog = screen.getByRole("dialog", { name: "Add a place" });
    await user.type(within(dialog).getByLabelText("Name"), "Rack D");
    await user.click(within(dialog).getByRole("checkbox", { name: "Divide into columns and rows" }));
    await user.clear(within(dialog).getByLabelText("Columns"));
    await user.type(within(dialog).getByLabelText("Columns"), "9".repeat(400));
    await user.click(within(dialog).getByRole("button", { name: "Add place" }));

    expect((await within(dialog).findByRole("alert")).textContent).toBe("Enter the columns and rows as whole numbers.");
    expect(api.sent("POST", PLACES)).toHaveLength(0);
  });

  test("making a shelf smaller past its spools is refused, and the dialog says which", async () => {
    const refusal = "Move E5NHT first. A spool sits in, or has its home in, a column or row this would remove.";
    const { api, user } = await open(places, {
      [`PATCH ${PLACES}/${SHELF_A}`]: { status: 409, body: { error: refusal } },
    });

    await user.click(within(card("Shelf A")).getByRole("button", { name: "Edit" }));
    const dialog = screen.getByRole("dialog", { name: "Edit Shelf A" });
    expect((within(dialog).getByLabelText("Columns") as HTMLInputElement).value).toBe("3");
    await user.clear(within(dialog).getByLabelText("Rows"));
    await user.type(within(dialog).getByLabelText("Rows"), "1");
    await user.click(within(dialog).getByRole("button", { name: "Save" }));

    expect((await within(dialog).findByRole("alert")).textContent).toBe(refusal);
    expect(api.sent("PATCH", `${PLACES}/${SHELF_A}`)[0]?.body).toEqual({ name: "Shelf A", columns: 3, rows: 1 });
  });

  test("a place with spools in it is not deleted, and says why", async () => {
    const refusal = "Move its spools first. A place with spools in it is not deleted.";
    const { user } = await open(places, { [`DELETE ${PLACES}/${DRYER}`]: { status: 409, body: { error: refusal } } });

    await user.click(within(card("Sunlu dryer")).getByRole("button", { name: "Edit" }));
    const dialog = screen.getByRole("dialog", { name: "Edit Sunlu dryer" });
    await user.click(within(dialog).getByRole("button", { name: "Delete place" }));

    expect((await within(dialog).findByRole("alert")).textContent).toBe(refusal);
  });
});

describe("Holding", () => {
  test("explains which spools wait here even when it is empty", async () => {
    await open();
    const holding = within(card("Holding"));
    expect(holding.getByText("No spools")).toBeTruthy();
    expect(
      holding.getByText("New, imported, unloaded and displaced spools wait here until you give them a place."),
    ).toBeTruthy();
  });

  test("a spool with a home says where it is and Return puts it back", async () => {
    const out = chip("K2BWN", "Charcoal", { home: "Shelf A, column 3, row 1" });
    const loose = chip("K7Q2M", "Aqua Blue");
    const before: Places = { ...places, not_placed: [out, loose] };
    let returned = false;
    const { api, user } = await open(before, {
      [`GET ${PLACES}`]: () => ({ body: returned ? { ...places, not_placed: [loose] } : before }),
      "POST /api/filament/spools/K2BWN/return": () => {
        returned = true;
        return { body: {} };
      },
    });

    const holding = within(card("Holding"));
    expect(holding.getByText("Its home is Shelf A, column 3, row 1.")).toBeTruthy();
    expect(holding.getAllByRole("button", { name: /^Return/ })).toHaveLength(1);
    await user.click(holding.getByRole("button", { name: "Return spool K2BWN to Shelf A, column 3, row 1" }));

    expect(api.sent("POST", "/api/filament/spools/K2BWN/return")).toHaveLength(1);
    expect(await within(card("Holding")).findByText("1 spool")).toBeTruthy();
    expect(within(card("Holding")).queryByText(/Its home is/)).toBeNull();
  });

  test("a Return that is refused says why", async () => {
    const refusal = "It has no storage place to go back to. Use Move.";
    const { user } = await open(
      { ...places, not_placed: [chip("K2BWN", "Charcoal", { home: "Shelf A" })] },
      { "POST /api/filament/spools/K2BWN/return": { status: 409, body: { error: refusal } } },
    );

    await user.click(within(card("Holding")).getByRole("button", { name: "Return spool K2BWN to Shelf A" }));

    expect((await within(card("Holding")).findByRole("alert")).textContent).toBe(refusal);
  });
});
