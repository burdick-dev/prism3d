import { expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import type { OnePlace } from "../../data/places";
import { inRack, listed, RACK_C, rack } from "./answers";
import { dialog, mountDetail, mountPlaces, page, path, type Routes, region, usePlaceFixture } from "./fixture";

usePlaceFixture();

const rackPath = `${path}/${RACK_C}`;
const heading = (name = "Rack C") => screen.findByRole("heading", { name, level: 1 });
const view = () => within(screen.getByRole("group", { name: "Show" }));
const print = () => screen.getByRole("link", { name: "Print place code" });
const linkTo = (name: string) => screen.getByRole("link", { name }).getAttribute("href");

async function open(search = "", answer: OnePlace = rack, routes: Routes = {}, narrow = false) {
  const result = await mountDetail(RACK_C, search, { [`GET ${rackPath}`]: { body: answer }, ...routes }, { narrow });
  await heading(answer.place.path);
  return result;
}

test("a disabled grid ignores a deep link to a former spot", async () => {
  await open("?view=every&spot=1-1", { ...rack, place: { ...rack.place, columns: 1, rows: 1 } });
  expect(view().queryByRole("button", { name: "Columns and rows" })).toBeNull();
  expect(screen.queryByRole("group", { name: "Only" })).toBeNull();
  expect(linkTo("Black")).toBe("/filament/spools/B3XR9");
});

test("the by-filament view is default and selecting grid keeps it in the URL", async () => {
  await open();
  expect(view().getByRole("button", { name: "One row per filament" }).getAttribute("aria-pressed")).toBe("true");
  await screen.findByRole("region", { name: "By filament" });
  fireEvent.click(view().getByRole("button", { name: "Columns and rows" }));
  const grid = await screen.findByRole("region", { name: "Columns and rows" });
  expect(window.location.search).toBe("?view=spots");
  expect(within(grid).getByRole("button", { name: "Column 1, row 1: 2 spools" }).tagName).toBe("BUTTON");
});

test("a grid spot opens only its spools and its chip returns to the grid", async () => {
  await open("?view=spots");
  const grid = within(await screen.findByRole("region", { name: "Columns and rows" }));
  expect(grid.getAllByText("Empty")).toHaveLength(23);
  fireEvent.click(grid.getByRole("button", { name: "Column 1, row 1: 2 spools" }));
  await screen.findByRole("link", { name: "Prusa Orange" });
  expect(window.location.search).toBe("?view=every&spot=1-1");
  expect(linkTo("Aqua Blue")).toBe("/filament/spools/K7Q2M");
  expect(screen.queryByRole("link", { name: "Black" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Column 1, row 1, show all again" }));
  await screen.findByRole("region", { name: "Columns and rows" });
  expect(window.location.search).toBe("?view=spots");
});

test("No spot yet opens the unsorted spools on their own", async () => {
  await open("?view=spots");
  const grid = within(await screen.findByRole("region", { name: "Columns and rows" }));
  fireEvent.click(grid.getByRole("button", { name: /without a column and row/ }));
  await screen.findByRole("link", { name: "Black" });
  expect(window.location.search).toBe("?view=every&spot=none");
  expect(screen.queryByRole("link", { name: "Aqua Blue" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "No spot yet, show all again" }));
  await screen.findByRole("region", { name: "Columns and rows" });
  expect(window.location.search).toBe("?view=spots");
});

test("on a phone the grid presents one bookcase and can switch columns", async () => {
  await open("?view=spots", rack, {}, true);
  const column = within(await screen.findByRole("region", { name: "Column 1" }));
  expect(column.getByRole("button", { name: "Column 1, row 1: 2 spools" }).tagName).toBe("BUTTON");
  fireEvent.click(column.getByRole("button", { name: "Col 2" }));
  const second = within(await screen.findByRole("region", { name: "Column 2" }));
  expect(second.getAllByText("Empty")).toHaveLength(6);
});

test("filament rows show totals and open only the chosen filament", async () => {
  await open();
  expect(screen.getAllByRole("definition").map((value) => value.textContent)).toEqual(["3", "2", "1.9 kg", "1"]);
  const list = within(await screen.findByRole("region", { name: "By filament" }));
  fireEvent.click(list.getByRole("button", { name: /Prusament PETG/ }));
  await screen.findByRole("link", { name: "Prusa Orange" });
  expect(window.location.search).toBe("?view=every&filament=prusa-petg");
  expect(screen.queryByRole("link", { name: "Aqua Blue" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Prusament PETG, show all again" }));
  await screen.findByRole("region", { name: "By filament" });
  expect(window.location.search).toBe("");
  expect(screen.queryByRole("group", { name: "Only" })).toBeNull();
});

test("Show all reveals the ninth filament so its spool can be opened", async () => {
  const groups = [
    ...rack.shelf.groups,
    ...Array.from({ length: 7 }, (_, index) => ({
      filament: {
        id: `pla-${index}`,
        brand: "Invented",
        name: `PLA ${index}`,
        material: "PLA",
        diameters: [1.75],
        drying: null,
      },
      spools: [listed(`EXTR${index}`, `Blue ${index}`, { place: inRack(null, null) })],
    })),
  ];
  await open("", { ...rack, shelf: { ...rack.shelf, groups } });
  const rows = within(await screen.findByRole("region", { name: "By filament" }));
  expect(rows.getAllByRole("listitem")).toHaveLength(8);
  expect(rows.queryByRole("button", { name: /PLA 6/ })).toBeNull();
  fireEvent.click(rows.getByRole("button", { name: "Show all →" }));
  fireEvent.click(await rows.findByRole("button", { name: /PLA 6/ }));
  await screen.findByRole("link", { name: "Blue 6" });
  expect(window.location.search).toBe("?view=every&filament=pla-6");
});

test("search and material combine without discarding the chosen view", async () => {
  const { element } = await open("?view=every");
  if (!("updateComplete" in element)) throw new Error("The mounted place must be a Lit element");
  fireEvent.click(screen.getByRole("button", { name: "PLA" }));
  await element.updateComplete;
  expect(screen.queryByRole("link", { name: "Prusa Orange" })).toBeNull();
  const query = screen.getByRole("searchbox", { name: "Find a spool in Rack C" });
  fireEvent.input(query, { target: { value: "aqua" } });
  await element.updateComplete;
  expect(screen.queryByRole("link", { name: "Black" })).toBeNull();
  expect(linkTo("Aqua Blue")).toBe("/filament/spools/K7Q2M");
  expect(window.location.search).toBe("?q=aqua&material=PLA&view=every");
});

test.each([
  ["?view=every", null],
  ["?view=every&spot=a-b", null],
  ["?view=every&filament=gone", "A filament no longer here, show all again"],
] as const)("only chip names a known restriction from %s", async (search, name) => {
  await open(search);
  if (!name) {
    expect(screen.queryByRole("group", { name: "Only" })).toBeNull();
    return;
  }
  fireEvent.click(screen.getByRole("button", { name }));
  await screen.findByRole("region", { name: "By filament" });
  expect(window.location.search).toBe("");
});

test("a dryer and an external holder have no grid, and the holder has no Edit", async () => {
  const { element } = await open("", { ...rack, place: { ...rack.place, kind: "dryer", columns: null, rows: null } });
  expect(view().queryByRole("button", { name: "Columns and rows" })).toBeNull();
  await screen.findByRole("region", { name: "By filament" });
  element.remove();
  await open("", { ...rack, place: { ...rack.place, kind: "external", columns: null, rows: null } });
  expect(screen.queryByRole("button", { name: "Edit" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Rename" })).toBeNull();
});

async function edit(name: "Edit" | "Rename") {
  fireEvent.click(screen.getByRole("button", { name }));
  await screen.findByRole("dialog", { name: `${name} Rack C` });
}

function saveName(name: string) {
  fireEvent.input(dialog().getByRole("textbox", { name: "Name" }), { target: { value: name } });
  const form = dialog().getByRole<HTMLButtonElement>("button", { name: "Save" }).form;
  if (!form) throw new Error("Missing edit form");
  fireEvent.submit(form);
}

test("editing a shelf refreshes its heading and keeps its dimensions", async () => {
  let edited = false;
  const { api } = await open("", rack, {
    [`GET ${rackPath}`]: () => ({
      body: edited ? { ...rack, place: { ...rack.place, name: "Rack D", path: "Rack D" } } : rack,
    }),
    [`PATCH ${rackPath}`]: () => {
      edited = true;
      return { body: { code: RACK_C } };
    },
  });
  await edit("Edit");
  saveName("Rack D");
  await heading("Rack D");
  expect(api.sent("PATCH", rackPath)[0]?.body).toEqual({ name: "Rack D", columns: 4, rows: 6 });
  await waitFor(() => expect(screen.queryByRole("dialog") === null).toBe(true));
});

test("deleting an empty place navigates back to Places", async () => {
  await open("", { ...rack, shelf: { ...rack.shelf, groups: [] } }, { [`DELETE ${rackPath}`]: { status: 204 } });
  await edit("Edit");
  fireEvent.click(dialog().getByRole("button", { name: "Delete place" }));
  await waitFor(() => expect(window.location.pathname).toBe(page));
});

test("an AMS edit updates only its name", async () => {
  const { api } = await open(
    "",
    { ...rack, place: { ...rack.place, kind: "ams", columns: null, rows: null } },
    {
      [`PATCH ${rackPath}`]: { body: { code: RACK_C } },
    },
  );
  await edit("Rename");
  expect(dialog().queryByRole("textbox", { name: "Columns" })).toBeNull();
  saveName("H2D Workshop A");
  await waitFor(() => expect(screen.queryByRole("dialog") === null).toBe(true));
  expect(api.sent("PATCH", rackPath)[0]?.body).toEqual({ name: "H2D Workshop A" });
});

test("place labels use canonical code links through ingress and focus the printable label", async () => {
  const ingress = "/ingress-fixture";
  await mountDetail(RACK_C.toLowerCase(), "", { [`GET ${ingress}${rackPath}`]: { body: rack } }, { ingress });
  await heading();
  const preview = region("Place code").getByRole("img", { name: "Place code for Rack C" });
  expect(preview.getAttribute("src")).toBe(`${ingress}/api/filament/labels/places/${RACK_C}.png`);
  expect(print().getAttribute("href")).toBe(`${ingress}/api/filament/labels/places/${RACK_C}.pdf`);
  expect(print().getAttribute("target")).toBe("_blank");
  fireEvent.click(screen.getByRole("button", { name: "Place code" }));
  expect(document.activeElement).toBe(print());
});

test("the list's Code link reaches the canonical fragment and arrival focuses Print", async () => {
  const { element } = await mountPlaces({
    [`GET ${path}`]: {
      body: {
        places: [
          {
            ...rack.place,
            position: 0,
            printer: null,
            label: null,
            unit_model: null,
            positions: null,
            attached: false,
            reported: [],
            notes: [],
            spools: [],
          },
        ],
        not_placed: [],
      },
    },
  });
  const code = await screen.findByRole("link", { name: "Code for Rack C" });
  fireEvent.click(code);
  expect(window.location.pathname).toBe(`${page}/${RACK_C}`);
  expect(window.location.hash).toBe("#place-code");
  element.remove();
  await mountDetail(RACK_C, "#place-code", { [`GET ${rackPath}`]: { body: rack } });
  await heading();
  expect(document.activeElement).toBe(print());
});

test("changing the record aborts a late read and never replaces the current place", async () => {
  let finish: ((value: { body: OnePlace }) => void) | undefined;
  const pending = new Promise<{ body: OnePlace }>((resolve) => {
    finish = resolve;
  });
  const { element, api } = await mountDetail("SH2", "", {
    [`GET ${path}/SH2`]: () => pending,
    [`GET ${rackPath}`]: { body: rack },
  });
  await waitFor(() => expect(api.sent("GET", `${path}/SH2`)).toHaveLength(1));
  element.setAttribute("record-id", RACK_C);
  await heading();
  finish?.({ body: { ...rack, place: { ...rack.place, code: "SH2", name: "Shelf A", path: "Shelf A" } } });
  await pending;
  expect(screen.queryByRole("heading", { name: "Shelf A" })).toBeNull();
});
