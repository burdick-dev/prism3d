import { afterEach, describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { FilamentApp } from "../app";
import type { OnePlace } from "../data/places";
import type { Group, SpoolPlace } from "../data/spools";
import { card } from "./fixtures";
import { RACK_C } from "./place-fixtures";
import { groups, listed, shelf } from "./spool-fixtures";

/** Rack C, at a spot or at none. */
const inRack = (column: number | null, row: number | null): SpoolPlace => ({
  code: RACK_C,
  name: "Rack C",
  kind: "shelf",
  path: row === null ? "Rack C" : `Rack C, column ${column}, row ${row}`,
  column,
  row,
  position: null,
});

/** The three spools of the fixtures, two at column 1, row 1 and one with no spot. */
const racked: Group[] = [
  {
    ...nth(groups, 0),
    spools: [
      { ...nth(nth(groups, 0).spools, 0), place: inRack(1, 1) },
      { ...nth(nth(groups, 0).spools, 1), place: inRack(null, null) },
    ],
  },
  { ...nth(groups, 1), spools: [{ ...nth(nth(groups, 1).spools, 0), place: inRack(1, 1) }] },
];

const rack: OnePlace = {
  place: {
    code: RACK_C,
    name: "Rack C",
    kind: "shelf",
    path: "Rack C",
    columns: 4,
    rows: 6,
    dehumidifier: false,
    last_dried: null,
  },
  shelf: { ...shelf, groups: racked },
};

async function open(search = "", answer: OnePlace = rack) {
  window.history.replaceState(null, "", `/filament/places/${RACK_C}${search}`);
  fakeApi({ [`GET /api/filament/places/${RACK_C}`]: { body: answer } });
  render(<FilamentApp />);
  await screen.findByRole("heading", { level: 1, name: "Rack C" });
  return userEvent.setup();
}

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

const view = () => screen.getByRole("group", { name: "Show" });
const spots = () => screen.getByRole("region", { name: /^Columns and rows$|^Column \d+$/ });

test("a shelf without a grid ignores an old spot link instead of hiding spools", async () => {
  await open("?view=every&spot=1-1", {
    place: { ...rack.place, columns: 1, rows: 1 },
    shelf: {
      ...shelf,
      groups: groups.map((group) => ({
        ...group,
        spools: group.spools.map((spool) => ({ ...spool, place: inRack(null, null) })),
      })),
    },
  });

  expect(screen.getByText("Shelf · 3 spools")).toBeTruthy();
  expect(within(view()).queryByRole("button", { name: "Columns and rows" })).toBeNull();
  expect(screen.queryByRole("group", { name: "Only" })).toBeNull();
  expect(screen.getByRole("link", { name: "Black" })).toBeTruthy();
});

describe("One place", () => {
  test("a shelf opens on one row per filament, with Columns and rows to choose", async () => {
    const user = await open();

    expect(within(view()).getByRole("button", { name: "One row per filament" }).getAttribute("aria-pressed")).toBe(
      "true",
    );
    expect(screen.getByRole("region", { name: "By filament" })).toBeTruthy();
    await user.click(within(view()).getByRole("button", { name: "Columns and rows" }));

    expect(window.location.search).toBe("?view=spots");
    expect(within(spots()).getByText("24 spots")).toBeTruthy();
  });

  test("Columns and rows shows every spot, and a spot opens its spools under a chip that goes back", async () => {
    const user = await open("?view=spots");

    expect(screen.getByText("Shelf · 4 columns × 6 rows · 3 spools")).toBeTruthy();
    expect(within(view()).getByRole("button", { name: "Columns and rows" }).getAttribute("aria-pressed")).toBe("true");
    expect(within(spots()).getByText("24 spots")).toBeTruthy();
    expect(within(spots()).getAllByText("Empty")).toHaveLength(23);
    expect(
      within(spots()).getByText("1 spool is on Rack C without a column and row. Open them to set one."),
    ).toBeTruthy();

    await user.click(within(spots()).getByRole("button", { name: "Column 1, row 1: 2 spools" }));

    expect(window.location.search).toBe("?view=every&spot=1-1");
    expect(screen.getByRole("link", { name: "Aqua Blue" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "Prusa Orange" })).toBeTruthy();
    expect(screen.queryByRole("link", { name: "Black" })).toBeNull();

    await user.click(screen.getByRole("button", { name: "Column 1, row 1, show all again" }));
    expect(window.location.search).toBe("?view=spots");
  });

  test("the spools with no spot yet open on their own", async () => {
    const user = await open("?view=spots");

    await user.click(within(spots()).getByRole("button", { name: /without a column and row/ }));

    expect(window.location.search).toBe("?view=every&spot=none");
    expect(screen.getByRole("link", { name: "Black" })).toBeTruthy();
    expect(screen.queryByRole("link", { name: "Aqua Blue" })).toBeNull();

    await user.click(screen.getByRole("button", { name: "No spot yet, show all again" }));
    expect(window.location.search).toBe("?view=spots");
  });

  test("on a phone it shows one column at a time", async () => {
    phone();
    const user = await open("?view=spots");

    expect(within(spots()).getByRole("heading", { name: "Column 1" })).toBeTruthy();
    expect(within(spots()).getByText("6 rows")).toBeTruthy();
    expect(within(spots()).getByRole("button", { name: "Column 1, row 1: 2 spools" })).toBeTruthy();
    await user.click(within(spots()).getByRole("button", { name: "Col 2" }));

    expect(within(spots()).getByRole("heading", { name: "Column 2" })).toBeTruthy();
    expect(within(spots()).getAllByText("Empty")).toHaveLength(6);
  });
});

describe("One place by filament", () => {
  test("counts what is in it, lists a row per filament, and a row opens its spools", async () => {
    const user = await open("?view=filaments");

    const counts = screen.getAllByRole("definition").map((count) => count.textContent);
    expect(counts).toEqual(["3", "2", "1.9 kg", "1"]);
    const rows = within(screen.getByRole("region", { name: "By filament" })).getAllByRole("button");
    expect(rows.map((row) => row.textContent)).toEqual([
      "Polymaker PolyTerra PLAPLA · 2 spools · 0.9 kg1 low›",
      "Prusament PETGPETG · 1 spool · 1.0 kg›",
    ]);

    await user.click(nth(rows, 1));

    expect(window.location.search).toBe("?view=every&filament=prusa-petg");
    expect(screen.getByRole("link", { name: "Prusa Orange" })).toBeTruthy();
    expect(screen.queryByRole("link", { name: "Aqua Blue" })).toBeNull();
    // The list says what it was narrowed to, and the chip goes back to one row per filament.
    expect(within(screen.getByRole("group", { name: "Only" })).getByRole("button").textContent).toBe(
      "Prusament PETG ×",
    );

    await user.click(screen.getByRole("button", { name: "Prusament PETG, show all again" }));
    expect(window.location.search).toBe("");
    expect(screen.getByRole("region", { name: "By filament" })).toBeTruthy();
    expect(screen.queryByRole("group", { name: "Only" })).toBeNull();
  });

  test("Show all counts the spools in the first eight rows and lets you open a hidden filament", async () => {
    const extra = Array.from({ length: 7 }, (_, index) => ({
      filament: card(`pla-${index}`, `PLA ${index}`),
      spools: [listed(`EXTR${index}`, `Blue ${index}`, { place: inRack(null, null) })],
    }));
    const user = await open("", {
      ...rack,
      shelf: { ...shelf, counts: { ...shelf.counts, spools: 10 }, groups: [...racked, ...extra] },
    });
    const rows = within(screen.getByRole("region", { name: "By filament" }));
    expect(rows.getByText("Showing 8 of 9 filaments · 9 of 10 spools")).toBeTruthy();
    expect(rows.getAllByRole("listitem")).toHaveLength(8);
    expect(rows.queryByRole("button", { name: /PLA 6/ })).toBeNull();

    await user.click(rows.getByRole("button", { name: /Show all/ }));
    expect(rows.getAllByRole("listitem")).toHaveLength(9);
    expect(rows.queryByRole("button", { name: /Show all/ })).toBeNull();
    expect(rows.queryByText(/^Showing /)).toBeNull();
    await user.click(rows.getByRole("button", { name: /PLA 6/ }));
    expect(window.location.search).toBe("?view=every&filament=pla-6");
    expect(screen.getByRole("link", { name: "Blue 6" })).toBeTruthy();
    expect(screen.queryByRole("link", { name: "Black" })).toBeNull();
  });

  test("a dryer has no columns and rows, and opens on a row per filament", async () => {
    await open("", {
      ...rack,
      place: { ...rack.place, kind: "dryer", columns: null, rows: null },
    });

    expect(screen.getByText("Dryer · 3 spools")).toBeTruthy();
    expect(within(view()).queryByRole("button", { name: "Columns and rows" })).toBeNull();
    expect(screen.getByRole("region", { name: "By filament" })).toBeTruthy();
  });
});

describe("Editing from One place", () => {
  test("Edit opens the place's form and saves it, then shows it again", async () => {
    let edited = false;
    window.history.replaceState(null, "", `/filament/places/${RACK_C}`);
    const api = fakeApi({
      [`GET /api/filament/places/${RACK_C}`]: () => ({
        body: edited ? { ...rack, place: { ...rack.place, name: "Rack D", path: "Rack D" } } : rack,
      }),
      [`PATCH /api/filament/places/${RACK_C}`]: () => {
        edited = true;
        return { body: { code: RACK_C } };
      },
    });
    render(<FilamentApp />);
    await screen.findByRole("heading", { level: 1, name: "Rack C" });
    const user = userEvent.setup();

    await user.click(screen.getByRole("button", { name: "Edit" }));
    const dialog = screen.getByRole("dialog", { name: "Edit Rack C" });
    await user.clear(within(dialog).getByLabelText("Name"));
    await user.type(within(dialog).getByLabelText("Name"), "Rack D");
    await user.click(within(dialog).getByRole("button", { name: "Save" }));

    expect(api.sent("PATCH", `/api/filament/places/${RACK_C}`)[0]?.body).toEqual({
      name: "Rack D",
      columns: 4,
      rows: 6,
    });
    expect(await screen.findByRole("heading", { level: 1, name: "Rack D" })).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  test("a deleted place goes back to Places", async () => {
    window.history.replaceState(null, "", `/filament/places/${RACK_C}`);
    fakeApi({
      [`GET /api/filament/places/${RACK_C}`]: { body: { ...rack, shelf: { ...shelf, groups: [] } } },
      [`DELETE /api/filament/places/${RACK_C}`]: { status: 204 },
      "GET /api/filament/places": { body: { places: [], not_placed: [] } },
      "GET /api/filament/reusable-spools": { body: { reusable_spools: [] } },
    });
    render(<FilamentApp />);
    await screen.findByRole("heading", { level: 1, name: "Rack C" });
    const user = userEvent.setup();

    await user.click(screen.getByRole("button", { name: "Edit" }));
    await user.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Delete place" }));

    expect(window.location.pathname).toBe("/filament/places");
  });

  test("an external holder has no Edit, since it is named after its printer", async () => {
    await open("", { ...rack, place: { ...rack.place, kind: "external", columns: null, rows: null } });

    expect(screen.queryByRole("button", { name: "Edit" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Rename" })).toBeNull();
  });

  test("an AMS is only renamed: its kind and positions come from its printer", async () => {
    window.history.replaceState(null, "", `/filament/places/${RACK_C}`);
    const api = fakeApi({
      [`GET /api/filament/places/${RACK_C}`]: {
        body: { ...rack, place: { ...rack.place, kind: "ams", columns: null, rows: null } },
      },
      [`PATCH /api/filament/places/${RACK_C}`]: { body: { code: RACK_C } },
    });
    render(<FilamentApp />);
    await screen.findByRole("heading", { level: 1, name: "Rack C" });
    const user = userEvent.setup();

    await user.click(screen.getByRole("button", { name: "Rename" }));
    const dialog = within(screen.getByRole("dialog", { name: "Rename Rack C" }));
    expect(dialog.queryByRole("textbox", { name: "Columns" })).toBeNull();
    await user.clear(dialog.getByRole("textbox", { name: "Name" }));
    await user.type(dialog.getByRole("textbox", { name: "Name" }), "H2D Workshop A");
    await user.click(dialog.getByRole("button", { name: "Save" }));

    expect(api.sent("PATCH", `/api/filament/places/${RACK_C}`)[0]?.body).toEqual({ name: "H2D Workshop A" });
  });
});
