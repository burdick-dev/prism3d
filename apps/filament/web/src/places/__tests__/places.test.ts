import { expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import type { PlaceCard, Places } from "../../data/places";
import { shelf } from "../../my-spools/__tests__/fixtures";
import { AMS, at, CABINET, chip, DETACHED, DRYER, place, places, RACK_C, RIGHT, SHELF_A } from "./answers";
import { mountPlaces, path, type Routes, region, streamPath, usePlaceFixture } from "./fixture";

usePlaceFixture();

function changed(code: string, values: Partial<PlaceCard>): Places {
  return { ...places, places: places.places.map((entry) => (entry.code === code ? { ...entry, ...values } : entry)) };
}

async function open(body: Places = places, routes: Routes = {}, narrow = false) {
  const { api } = await mountPlaces(
    {
      [`GET ${path}`]: { body },
      "GET /api/filament/reusable-spools": {
        body: { reusable_spools: [{ id: "bambu", name: "Bambu reusable spool", empty_grams: 250 }] },
      },
      ...routes,
    },
    { narrow },
  );
  await screen.findByRole("region", { name: "Shelf A" });
  return api;
}

const spot = (name: string, label: string) => within(region(name).getByRole("region", { name: label }));
const linked = (scope: ReturnType<typeof within>, name: string | RegExp) =>
  scope.getByRole("link", { name }).getAttribute("href");

test("a shelf draws its grid, including empty cells and spools without a spot", async () => {
  await open();
  expect(linked(spot("Shelf A", "Column 1, row 1"), /Black · D4GKR/)).toBe("/filament/spools/D4GKR");
  expect(linked(spot("Shelf A", "Column 2, row 2"), /Jade White · E5NHT/)).toBe("/filament/spools/E5NHT");
  expect(spot("Shelf A", "Column 3, row 1").queryByRole("link")).toBeNull();
  expect(spot("Shelf A", "Column 3, row 2").queryByRole("link")).toBeNull();
  expect(linked(spot("Shelf A", "No spot yet"), /Galaxy Black · X3CPV/)).toBe("/filament/spools/X3CPV");
});

test("a cabinet with one column labels its rows and never implies live climate", async () => {
  await open();
  expect(linked(spot("Dry cabinet", "Row 1"), /Charcoal · P5TGH/)).toBe("/filament/spools/P5TGH");
  expect(spot("Dry cabinet", "Row 2").queryByRole("link")).toBeNull();
  expect(region("Dry cabinet").queryByRole("region", { name: "No spot yet" })).toBeNull();
  expect(region("Dry cabinet").queryByRole("list", { name: "External climate" })).toBeNull();
});

test("a one-spot place lists its spools without drawing a grid", async () => {
  await open(
    changed(SHELF_A, { columns: 1, rows: 1, spools: [chip("D4GKR", "Black", at(1, 1)), chip("X3CPV", "Galaxy")] }),
  );
  expect(region("Shelf A").queryByRole("region")).toBeNull();
  expect(linked(region("Shelf A"), /D4GKR/)).toBe("/filament/spools/D4GKR");
  expect(linked(region("Shelf A"), /X3CPV/)).toBe("/filament/spools/X3CPV");
});

test.each([
  [1, 1],
  [4, 6],
] as const)("a crowded shelf (%d × %d) links to exact material filters", async (columns, rows) => {
  await open(changed(RACK_C, { columns, rows }));
  const rack = region("Rack C");
  expect(rack.queryByRole("region")).toBeNull();
  expect(rack.queryByRole("link", { name: /CRWDA/ })).toBeNull();
  expect(linked(rack, "PLA in Rack C: 9")).toBe("/filament/places/RC4?material=PLA");
  expect(linked(rack, "PETG in Rack C: 4")).toBe("/filament/places/RC4?material=PETG");
  expect(linked(rack, "Open Rack C →")).toBe("/filament/places/RC4");
});

test("Other links to the unknown filament, not an invented material", async () => {
  await open(changed(SHELF_A, { columns: 4, spools: [chip("OTHRA", "Gray", { filament: null })] }));
  expect(linked(region("Shelf A"), "Other in Shelf A: 1")).toBe("/filament/places/SH2?view=every&filament=unknown");
});

test("on a phone a three-column shelf condenses but a one-column cabinet still draws", async () => {
  await open(places, {}, true);
  expect(region("Shelf A").queryByRole("region")).toBeNull();
  expect(linked(region("Shelf A"), "Open Shelf A →")).toBe("/filament/places/SH2");
  expect(linked(spot("Dry cabinet", "Row 1"), /P5TGH/)).toBe("/filament/spools/P5TGH");
});

test("a dryer lists its spools and reusable types load independently", async () => {
  await open();
  expect(linked(region("Sunlu dryer"), /M2FZC/)).toBe("/filament/spools/M2FZC");
  const reusable = region("Reusable spools");
  expect((await reusable.findByRole("listitem")).getElementsByTagName("strong")[0]?.textContent).toBe(
    "Bambu reusable spool",
  );
});

test("printer places show AMS positions and external holders with independent contents", async () => {
  await open();
  const printer = region("H2D Workshop");
  const ams = within(printer.getByRole("region", { name: "H2D Workshop A" }));
  expect(linked(ams, "H2D Workshop A")).toBe(`/filament/places/${AMS}`);
  const position = (number: number) => within(ams.getByRole("region", { name: `H2D Workshop A, position ${number}` }));
  expect(linked(position(1), /C3MWP/)).toBe("/filament/spools/C3MWP");
  expect(linked(position(2), /K7Q2M/)).toBe("/filament/spools/K7Q2M");
  for (const number of [3, 4]) expect(position(number).queryByRole("link")).toBeNull();
  const left = within(printer.getByRole("region", { name: "H2D Workshop External left" }));
  expect(linked(left, "External left")).toBe("/filament/places/EX7");
  expect(linked(region("H2D Workshop External right"), /R7YDQ/)).toBe("/filament/spools/R7YDQ");
});

test("a detached AMS keeps its spools and a rename refreshes its card", async () => {
  let edited = false;
  const api = await open(places, {
    [`GET ${path}`]: () => ({ body: edited ? changed(DETACHED, { name: "Spare AMS" }) : places }),
    [`PATCH ${path}/${DETACHED}`]: () => {
      edited = true;
      return { body: { code: DETACHED } };
    },
  });
  const detached = region("H2D Workshop B");
  expect(linked(detached, /F4JTZ/)).toBe("/filament/spools/F4JTZ");
  fireEvent.click(detached.getByRole("button", { name: "Rename H2D Workshop B" }));
  await screen.findByRole("dialog", { name: "Rename H2D Workshop B" });
  expect(editor().queryByLabelText("Rows")).toBeNull();
  change("Name", "Spare AMS");
  submit("Save");
  await screen.findByRole("region", { name: "Spare AMS" });
  expect(api.sent("PATCH", `${path}/${DETACHED}`)[0]?.body).toEqual({ name: "Spare AMS" });
});

test("a removed holder keeps its spools but cannot be renamed", async () => {
  await open(changed(RIGHT, { printer: null }));
  const removed = region("H2D Workshop External right");
  expect(linked(removed, /R7YDQ/)).toBe("/filament/spools/R7YDQ");
  expect(linked(removed, "H2D Workshop External right")).toBe(`/filament/places/${RIGHT}`);
  expect(removed.queryByRole("button", { name: /Rename/ })).toBeNull();
});

test("on a phone Printers appears between Holding and Reusable spools", async () => {
  await open(places, {}, true);
  const relevant = ["Holding", "H2D Workshop", "H2D Workshop B", "Reusable spools"];
  const labels = screen.getAllByRole("region").map((node) => node.getAttribute("aria-label"));
  expect(labels.filter((label) => label !== null && relevant.includes(label))).toEqual(relevant);
});

test("no printer places means no Printers column", async () => {
  await open({ ...places, places: places.places.filter((place) => place.printer === null) });
  expect(screen.queryByRole("heading", { name: "Printers" })).toBeNull();
});

const editor = () => within(screen.getByRole("dialog"));
const change = (label: string, value: string) => fireEvent.input(editor().getByLabelText(label), { target: { value } });
const toggleGrid = () =>
  editor().getByRole<HTMLInputElement>("checkbox", { name: "Divide into columns and rows" }).click();
const dialogClosed = () => waitFor(() => expect(screen.queryByRole("dialog") === null).toBe(true));

function submit(label: string) {
  const form = editor().getByRole<HTMLButtonElement>("button", { name: label }).form;
  if (!form) throw new Error(`No form for ${label}`);
  fireEvent.submit(form);
}

async function edit(name: string) {
  fireEvent.click(region(name).getByRole("button", { name: "Edit" }));
  await screen.findByRole("dialog", { name: `Edit ${name}` });
}

async function add() {
  fireEvent.click(screen.getByRole("button", { name: "Add a place" }));
  await screen.findByRole("dialog", { name: "Add a place" });
}

test("a new shelf starts without dimensions and needs only a name", async () => {
  const api = await open(places, { [`POST ${path}`]: { status: 201, body: { code: "NW2" } } });
  await add();
  expect(editor().getByRole<HTMLInputElement>("checkbox", { name: "Divide into columns and rows" }).checked).toBe(
    false,
  );
  expect(editor().queryByLabelText("Columns")).toBeNull();
  expect(editor().queryByLabelText("Rows")).toBeNull();
  change("Name", "Rack D");
  submit("Add place");
  await dialogClosed();
  expect(api.sent("POST", path)[0]?.body).toEqual({ name: "Rack D", kind: "shelf", columns: 1, rows: 1 });
});

test("editing a cabinet preserves its dehumidifier and can enable a grid", async () => {
  const api = await open(changed(CABINET, { rows: 1 }), { [`PATCH ${path}/${CABINET}`]: { body: { code: CABINET } } });
  await edit("Dry cabinet");
  expect(editor().queryByLabelText("Rows")).toBeNull();
  toggleGrid();
  submit("Save");
  await dialogClosed();
  expect(api.sent("PATCH", `${path}/${CABINET}`)[0]?.body).toEqual({
    name: "Dry cabinet",
    columns: 2,
    rows: 2,
    dehumidifier: true,
  });
});

test("adding a cabinet saves its dimensions and descriptive dehumidifier", async () => {
  const cabinet = place("NW2", "Bin", { kind: "cabinet", columns: 2, rows: 3, dehumidifier: true });
  let added = false;
  const api = await open(places, {
    [`GET ${path}`]: () => ({ body: added ? { ...places, places: [...places.places, cabinet] } : places }),
    [`POST ${path}`]: () => {
      added = true;
      return { status: 201, body: { code: cabinet.code } };
    },
  });
  await add();
  expect(editor().queryByRole("checkbox", { name: "It has a dehumidifier" })).toBeNull();
  fireEvent.click(editor().getByRole("button", { name: "Cabinet" }));
  change("Name", "Bin");
  toggleGrid();
  await editor().findByLabelText("Rows");
  change("Rows", "3");
  editor().getByRole<HTMLInputElement>("checkbox", { name: "It has a dehumidifier" }).click();
  submit("Add place");
  await screen.findByRole("region", { name: "Bin" });
  expect(api.sent("POST", path)[0]?.body).toEqual({
    name: "Bin",
    kind: "cabinet",
    columns: 2,
    rows: 3,
    dehumidifier: true,
  });
});

test("changing to dryer clears a grid error and sends no dimensions", async () => {
  const api = await open(places, { [`POST ${path}`]: { status: 201, body: { code: "NW2" } } });
  await add();
  toggleGrid();
  await editor().findByLabelText("Rows");
  change("Rows", "");
  submit("Add place");
  expect((await editor().findByRole("alert")).getAttribute("data-error")).toBe("not_whole");
  fireEvent.click(editor().getByRole("button", { name: "Dryer" }));
  await waitFor(() => expect(editor().queryByLabelText("Rows") === null).toBe(true));
  expect(editor().queryByRole("alert")).toBeNull();
  change("Name", "Oven");
  submit("Add place");
  await dialogClosed();
  expect(api.sent("POST", path)[0]?.body).toEqual({ name: "Oven", kind: "dryer" });
});

test("a grid needs two spots, and turning it off ignores its draft", async () => {
  const api = await open(places, { [`PATCH ${path}/${CABINET}`]: { body: { code: CABINET } } });
  await edit("Dry cabinet");
  expect(editor().queryByRole("group", { name: "Kind" })).toBeNull();
  change("Rows", "1");
  submit("Save");
  expect((await editor().findByRole("alert")).getAttribute("data-error")).toBe("too_few");
  toggleGrid();
  await waitFor(() => expect(editor().queryByLabelText("Rows") === null).toBe(true));
  submit("Save");
  await dialogClosed();
  expect(api.sent("PATCH", `${path}/${CABINET}`)[0]?.body).toEqual({
    name: "Dry cabinet",
    columns: 1,
    rows: 1,
    dehumidifier: true,
  });
});

test("a shelf's shrink refusal preserves the original dimensions for recovery", async () => {
  const api = await open(places, {
    [`PATCH ${path}/${SHELF_A}`]: { status: 409, body: { error: "Move E5NHT first." } },
  });
  await edit("Shelf A");
  toggleGrid();
  await waitFor(() => expect(editor().queryByLabelText("Rows") === null).toBe(true));
  submit("Save");
  await editor().findByRole("alert");
  expect(api.sent("PATCH", `${path}/${SHELF_A}`)[0]?.body).toEqual({ name: "Shelf A", columns: 1, rows: 1 });
  toggleGrid();
  await waitFor(() => expect(editor().getByLabelText<HTMLInputElement>("Columns").value).toBe("3"));
  expect(editor().getByLabelText<HTMLInputElement>("Rows").value).toBe("2");
  expect(editor().queryByRole("alert")).toBeNull();
});

test("a whole number too large to represent is refused before saving", async () => {
  const api = await open();
  await add();
  toggleGrid();
  await editor().findByLabelText("Columns");
  change("Columns", "9".repeat(400));
  submit("Add place");
  expect((await editor().findByRole("alert")).getAttribute("data-error")).toBe("not_whole");
  expect(api.sent("POST", path)).toEqual([]);
});

test("an occupied dryer remains on Places after its delete is refused", async () => {
  await open(places, { [`DELETE ${path}/${DRYER}`]: { status: 409, body: { error: "Move its spools first." } } });
  await edit("Sunlu dryer");
  fireEvent.click(editor().getByRole("button", { name: "Delete place" }));
  await editor().findByRole("alert");
  fireEvent.click(editor().getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(linked(region("Sunlu dryer"), /M2FZC/)).toBe("/filament/spools/M2FZC"));
});

test("Edit order writes the moved order without changing printer placements", async () => {
  const api = await open(places, { [`PUT ${path}/order`]: { status: 204 } });
  fireEvent.click(screen.getByRole("button", { name: "Edit order" }));
  fireEvent.click(await screen.findByRole("button", { name: "Move Sunlu dryer up" }));
  fireEvent.click(screen.getByRole("button", { name: "Save order" }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Order of places" }) === null).toBe(true));
  expect(api.sent("PUT", `${path}/order`)[0]?.body).toEqual({ codes: [SHELF_A, CABINET, DRYER, RACK_C] });
});

test("a refused place order stays editable until the same draft saves", async () => {
  const orderPath = `${path}/order`;
  const api = await open(places, { [`PUT ${orderPath}`]: { status: 409, body: { error: "Order changed" } } });
  fireEvent.click(screen.getByRole("button", { name: "Edit order" }));
  const section = await screen.findByRole("region", { name: "Order of places" });
  const order = within(section);
  fireEvent.click(order.getByRole("button", { name: "Move Sunlu dryer up" }));
  fireEvent.click(order.getByRole("button", { name: "Save order" }));
  await waitFor(() => expect(section.querySelector('[role="alert"]')?.tagName).toBe("P"), { container: section });
  api.route(`PUT ${orderPath}`, { status: 204 });
  fireEvent.click(order.getByRole("button", { name: "Save order" }));
  await waitFor(() => expect(section.isConnected).toBe(false), { container: section });
  expect(api.sent("PUT", orderPath).at(-1)?.body).toEqual({ codes: [SHELF_A, CABINET, DRYER, RACK_C] });
});

test("the Places dryer opens a manual run without recording when it is canceled", async () => {
  const api = await open(places, { "GET /api/filament/spools": { body: shelf } });
  fireEvent.click(screen.getByRole("button", { name: "Record drying in Sunlu dryer" }));
  const recording = await screen.findByRole("dialog", { name: "Record drying" });
  const doing = within(recording);
  await waitFor(() => expect(doing.getByRole("button", { name: "Save drying" })).toHaveProperty("disabled", false), {
    container: recording,
  });
  expect(doing.getByRole("combobox", { name: "Where" })).toHaveProperty("value", DRYER);
  fireEvent.click(doing.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(recording.isConnected).toBe(false), { container: recording });
  expect(api.sent("POST", "/api/filament/drying")).toEqual([]);
});

test("Return removes the spool from Holding only after it is saved", async () => {
  const out = chip("K2BWN", "Charcoal", { home: "Shelf A, column 3, row 1" });
  const loose = chip("K7Q2M", "Aqua Blue");
  const before = { ...places, not_placed: [out, loose] };
  let returned = false;
  await open(before, {
    [`GET ${path}`]: () => ({ body: returned ? { ...places, not_placed: [loose] } : before }),
    "POST /api/filament/spools/K2BWN/return": () => {
      returned = true;
      return { body: {} };
    },
  });
  const holding = region("Holding");
  fireEvent.click(holding.getByRole("button", { name: "Return spool K2BWN to Shelf A, column 3, row 1" }));
  await waitFor(() => expect(holding.queryByRole("link", { name: /K2BWN/ }) === null).toBe(true));
  expect(linked(holding, /K7Q2M/)).toBe("/filament/spools/K7Q2M");
});

test("a refused Return keeps its spool in Holding and allows retry", async () => {
  await open(
    { ...places, not_placed: [chip("K2BWN", "Charcoal", { home: "Shelf A" })] },
    {
      "POST /api/filament/spools/K2BWN/return": { status: 409, body: { error: "Use Move." } },
    },
  );
  const holding = region("Holding");
  const button = holding.getByRole<HTMLButtonElement>("button", { name: "Return spool K2BWN to Shelf A" });
  fireEvent.click(button);
  await holding.findByRole("alert");
  expect(button.disabled).toBe(false);
  expect(linked(holding, /K2BWN/)).toBe("/filament/spools/K2BWN");
});

test("a failed refresh marks the last Places answer stale until the stream recovers it", async () => {
  const { api } = await mountPlaces(
    {
      [`GET ${path}`]: { body: places },
      "GET /api/filament/reusable-spools": { body: { reusable_spools: [] } },
    },
    {
      beforeMount: (api) => {
        api.stream(streamPath);
      },
    },
  );
  await screen.findByRole("region", { name: "Shelf A" });
  const stream = api.stream(streamPath);
  api.route(`GET ${path}`, { status: 503 });
  stream.send("places", {});
  await screen.findByRole("alert");
  expect(linked(spot("Shelf A", "Column 1, row 1"), /D4GKR/)).toBe("/filament/spools/D4GKR");
  api.route(`GET ${path}`, { body: changed(SHELF_A, { name: "Recovered shelf" }) });
  stream.send("places", {});
  await screen.findByRole("region", { name: "Recovered shelf" });
  expect(screen.queryByRole("alert")).toBeNull();
});

test("losing the session removes the previously visible stock and its assignment controls", async () => {
  const { runtime } = await mountPlaces({ [`GET ${path}`]: { body: places } });
  await screen.findByRole("region", { name: "Shelf A" });
  runtime.setSession(null);
  await screen.findByRole("status");
  expect(screen.queryByRole("region", { name: "Shelf A" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Add a place" })).toBeNull();
});
