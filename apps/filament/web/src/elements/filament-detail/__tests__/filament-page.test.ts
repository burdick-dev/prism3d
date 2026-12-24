import { afterEach, expect, test } from "bun:test";
import { fireEvent } from "@testing-library/dom";
import { mount, open, screen, waitFor, within } from "../../../__tests__/fixture";
import { card, overview, page, polyterra, result, threeDFila } from "../../../catalog/__tests__/fixtures";
import type { Erratum, Filament } from "../../../data/catalog";
import { shelf } from "../../../my-spools/__tests__/fixtures";

afterEach(() => {
  document.body.replaceChildren();
  window.sessionStorage.clear();
});

const id = polyterra.filament.id;
const DETAIL = `GET /api/filament/catalog/filaments/${id}`;
const catalog = "/filament/catalog";
const SHELF = "GET /api/filament/spools";

const show = (filament: Filament = polyterra.filament) =>
  mount(
    "filament-filament-detail",
    {
      [DETAIL]: { body: { ...polyterra, filament } },
      [SHELF]: { body: shelf },
    },
    { attributes: { "record-id": id } },
  );

const terms = (panel: HTMLElement) =>
  within(panel)
    .getAllByRole("term")
    .map((term) => term.textContent);
function value(panel: HTMLElement, field: string) {
  const term = within(panel)
    .getAllByRole("term")
    .find((term) => term.textContent === field);
  if (!term?.parentElement) throw new Error(`Expected a tile for ${field}`);
  return within(term.parentElement)
    .getAllByRole("definition")
    .map((dd) => dd.textContent?.trim().replace(/\s+/g, " "));
}

test("a card opens the filament's page, and Back and its back link return to the catalog", async () => {
  const { user } = await open(`${catalog}?material=PLA`, {
    "GET /api/filament/catalog": { body: overview },
    "GET /api/filament/catalog/filaments": { body: page([card(id, "PolyTerra PLA")]) },
    [DETAIL]: { body: polyterra },
    [SHELF]: { body: shelf },
  });
  await user.click(await screen.findByRole("link", { name: "PolyTerra PLA" }));
  const opened = await screen.findByRole("heading", { level: 1, name: "PolyTerra PLA" });
  await waitFor(() => expect(document.activeElement).toBe(opened));
  window.history.back();
  const back = await screen.findByRole("heading", { name: "Filament", level: 1 });
  expect(document.activeElement).toBe(back);
  expect(window.location.search).toBe("?material=PLA");
  await user.click(await screen.findByRole("link", { name: "PolyTerra PLA" }));
  await user.click(await screen.findByRole("link", { name: "← Catalog" }));
  expect(window.location.pathname).toBe(catalog);
});

test("the Colors grid shows translated names in place and keeps links to the same colors", async () => {
  await mount(
    "filament-filament-detail",
    {
      [`GET /api/filament/catalog/filaments/${threeDFila.filament.id}`]: { body: threeDFila },
      [SHELF]: { body: shelf },
    },
    { attributes: { "record-id": threeDFila.filament.id } },
  );
  const grid = within(await screen.findByRole("region", { name: "Colors" }));
  expect(grid.getByRole("link", { name: "Yellow" }).getAttribute("href")).toBe(`${catalog}/colors/fixture-amarelo`);
  expect(grid.queryByText("Amarelo", { exact: true })).toBeNull();
  expect(grid.getByRole("link", { name: "Jabuticaba" }).getAttribute("href")).toBe(
    `${catalog}/colors/fixture-jabuticaba`,
  );
});

test("the Colors grid draws an approximation without changing the localized color or its link", async () => {
  const { filament } = threeDFila;
  const body = {
    ...threeDFila,
    filament: {
      ...filament,
      colors: filament.colors.map((color) => ({ ...color, hex: null, hexes: [] })),
    },
    approximate_swatches: { "fixture-amarelo": "#E5CC22" },
  };
  await mount(
    "filament-filament-detail",
    { [`GET /api/filament/catalog/filaments/${filament.id}`]: { body }, [SHELF]: { body: shelf } },
    { attributes: { "record-id": filament.id } },
  );
  const grid = within(await screen.findByRole("region", { name: "Colors" }));
  const yellow = grid.getByRole("link", { name: "Yellow" });
  expect(yellow.getAttribute("href")).toBe(`${catalog}/colors/fixture-amarelo`);
  expect(yellow.closest("li")?.querySelector<HTMLElement>(".swatch")?.style.background).toBe("#E5CC22");
  expect(
    grid
      .getByRole("link", { name: "Jabuticaba" })
      .closest("li")
      ?.querySelector(".swatch")
      ?.classList.contains("unknown"),
  ).toBe(true);
});

test("shows each color with what you own of it, the settings with their catalogs, and where to buy it", async () => {
  await show();
  const colors = within(await screen.findByRole("region", { name: "Colors" }));
  expect(colors.getAllByRole("link").map((a) => a.getAttribute("href"))).toEqual([
    `${catalog}/colors/polyterra-black`,
    `${catalog}/colors/polyterra-white`,
  ]);
  expect(screen.getByRole("link", { name: "Add a spool" }).getAttribute("href")).toBe(
    `/filament/spools/new?filament=${id}&color=polyterra-black`,
  );
  const print = screen.getByRole("region", { name: "Print settings" });
  expect(value(print, "Nozzle")).toEqual(["190–230 °C", "Open Filament DB"]);
  expect(value(print, "Dry")).toEqual(["55 °C · 6 h", "Open Filament DB"]);
  expect(value(print, "Max flow")).toEqual(["21 mm³/s", "OpenPrintTag"]);
  expect(value(print, "Enclosure")).toEqual(["Not needed", "Open Filament DB"]);
  expect(value(print, "Chamber")).toEqual(["Not needed", "Default for PLA · example.com ↗"]);
  expect(value(print, "Print speed")).toEqual(["—", "No catalog has it"]);
  const material = screen.getByRole("region", { name: "Material" });
  expect(value(material, "Density")).toEqual(["1.32 g/cm³", "Open Filament DB"]);
  expect(value(material, "Diameter")).toEqual(["± 0.02 mm", "Open Filament DB"]);
  expect(
    within(screen.getByRole("region", { name: "Sizes" }))
      .getByRole("link", { name: "Buy at Polymaker ↗" })
      .getAttribute("href"),
  ).toBe("https://example.com/buy/black");
});

test("the data sheet follows Colors, with results and links to the data and safety sheets", async () => {
  await show({
    ...polyterra.filament,
    datasheet: [
      result("tensile_strength", "XY", 52, "MPa", { made: "printed" }),
      result("tensile_strength", "Z", 30, "MPa", { made: "printed" }),
    ],
  });
  const datasheet = within(await screen.findByRole("region", { name: "Datasheet" }));
  expect(
    screen
      .getAllByRole("heading", { level: 2 })
      .slice(0, 3)
      .map((heading) => heading.textContent),
  ).toEqual(["Colors", "Datasheet", "Print settings"]);
  expect(datasheet.getByRole("link", { name: "Data sheet" }).getAttribute("href")).toBe(
    "https://example.com/polyterra.pdf",
  );
  expect(datasheet.getByRole("link", { name: "Safety sheet" }).getAttribute("href")).toBe(
    "https://example.com/polyterra-sds.pdf",
  );
  const tensile = within(datasheet.getByRole("row", { name: "Tensile strength 52 MPa 30 MPa" }));
  expect(tensile.getAllByRole("cell").map((cell) => cell.textContent?.trim())).toEqual(["52 MPa", "30 MPa"]);
  expect(screen.getAllByRole("link", { name: "Data sheet" })).toHaveLength(1);
});

test("lists your spools of the filament, each opening its spool", async () => {
  await show();
  const yours = within(await screen.findByRole("region", { name: "Your spools" }));
  expect(yours.getAllByRole("listitem")).toHaveLength(2);
  expect(yours.getByRole("link", { name: "Aqua Blue" }).getAttribute("href")).toBe("/filament/spools/K7Q2M");
  expect(yours.queryByRole("link", { name: "Prusa Orange" })).toBeNull();
});

function baseType() {
  const type = polyterra.filament.type;
  if (!type?.values.nozzle) throw new Error("The fixture's type needs nozzle settings");
  return { type, base: type.values.nozzle };
}

test("a setting the filament lacks comes from its type, and an unusual one is marked", async () => {
  const { type, base } = baseType();
  await show({
    ...polyterra.filament,
    material: "PLA+",
    nozzle: { min: 250, max: 250 },
    bed: null,
    drying: { temperature: 80, hours: null },
    density: 1.6,
    type: {
      ...type,
      values: {
        ...type.values,
        bed: { ...base, default: { min: 50, max: 60 }, source: "catalog", url: null, count: 54 },
        print_speed: { ...base, default: { min: 40, max: 200 }, source: "catalog", url: null, count: 1 },
        drying_temp: { ...base, default: { min: 50, max: 50 }, usual: { min: 45, max: 60 } },
        drying_hours: { ...base, default: { min: 6, max: 6 } },
        density: { ...base, default: { min: 1.24, max: 1.24 }, usual: { min: 1.1, max: 1.4 } },
      },
    },
  });
  const print = await screen.findByRole("region", { name: "Print settings" });
  expect(value(print, "Nozzle")).toEqual(["250 °C", "Open Filament DB", "⚠ Unusual for PLA: usually 190–230 °C"]);
  expect(value(print, "Bed")).toEqual(["50–60 °C", "Default for PLA · 54 filaments"]);
  expect(value(print, "Print speed")).toEqual(["40–200 mm/s", "Default for PLA · 1 filament"]);
  expect(value(print, "Dry")).toEqual([
    "80 °C · 6 h",
    "Open Filament DB · Hours: Default for PLA · example.com ↗",
    "⚠ Unusual for PLA: usually 45–60 °C",
  ]);
  expect(value(screen.getByRole("region", { name: "Material" }), "Density")).toEqual([
    "1.6 g/cm³",
    "Open Filament DB",
    "⚠ Unusual for PLA: usually 1.1–1.4 g/cm³",
  ]);
});

test("drying with both halves from the type names each half's source", async () => {
  const { type, base } = baseType();
  await show({
    ...polyterra.filament,
    drying: null,
    type: {
      ...type,
      values: {
        drying_temp: { ...base, default: { min: 50, max: 50 }, usual: null },
        drying_hours: { ...base, default: { min: 8, max: 8 }, usual: null, source: "catalog", url: null, count: 12 },
      },
    },
  });
  const print = await screen.findByRole("region", { name: "Print settings" });
  expect(value(print, "Dry")).toEqual([
    "50 °C · 8 h",
    "Temperature: Default for PLA · example.com ↗ · Hours: Default for PLA · 12 filaments",
  ]);
  expect(within(print).getByRole("link", { name: "example.com ↗" }).getAttribute("href")).toBe(
    "https://example.com/pla-guide",
  );
});

test.each([true, false])(
  "glass transition and melting point come from the sheet or type (sheet supplied: %s)",
  async (sheet) => {
    const { type, base } = baseType();
    await show({
      ...polyterra.filament,
      datasheet: sheet ? [result("glass_transition", null, 70, "°C", { source: "maker" })] : [],
      type: {
        ...type,
        values: {
          glass_transition: { ...base, default: { min: 60, max: 60 }, usual: { min: 55, max: 65 } },
          ...(sheet ? {} : { melting_temperature: { ...base, default: null, usual: null } }),
        },
      },
    });
    const material = await screen.findByRole("region", { name: "Material" });
    expect(value(material, "Glass transition")).toEqual(
      sheet
        ? ["70 °C", "Maker's data sheet", "⚠ Unusual for PLA: usually 55–65 °C"]
        : ["60 °C", "Default for PLA · example.com ↗"],
    );
    expect(value(material, "Melting point")).toEqual(
      sheet ? ["—", "No catalog has it"] : ["None", "Default for PLA · example.com ↗"],
    );
  },
);

test("an enclosure and drying the filament leaves out come from its type, naming it", async () => {
  const { type, base } = baseType();
  const absent = { ...base, default: null, usual: null };
  await show({
    ...polyterra.filament,
    drying: null,
    enclosure: null,
    type: {
      ...type,
      values: {
        enclosure: { ...absent, source: "catalog", url: null, count: 9, level: "recommended" },
        drying_temp: absent,
        drying_hours: absent,
      },
    },
  });
  const print = await screen.findByRole("region", { name: "Print settings" });
  expect(value(print, "Enclosure")).toEqual(["Recommended", "Default for PLA · 9 filaments"]);
  expect(value(print, "Dry")).toEqual(["Not needed", "Default for PLA · example.com ↗"]);
});

const sheet = "https://example.com/polyterra.pdf";
const bed: Erratum = {
  source: "maker",
  url: sheet,
  property: "bed",
  direction: null,
  value: 160,
  plus_minus: null,
  unit: "°C",
  quote: null,
  reason: "160 is outside 0 to 150",
  kind: "failed_check",
};
const modulus: Erratum = {
  ...bed,
  property: "tensile_modulus",
  direction: "Z",
  value: 1230,
  plus_minus: 1430,
  unit: "MPa",
  quote: "Tensile modulus (Z) ISO 527 1230 ± 1430 MPa",
  reason: "its reader doubts the pieces were printed",
  kind: "doubted",
};
const unplaced: Erratum = {
  ...bed,
  property: null,
  value: null,
  unit: null,
  quote: "Elongation at break ISO 527 > 650 %",
  reason: "a bound, not one exact result",
  kind: "excluded_by_rule",
};
const unfetched: Erratum = { ...unplaced, quote: null, reason: "not fetched: HTTP 404", kind: "not_fetched" };

test("each held-back value is marked where shown, and listed under the data sheet", async () => {
  await show({ ...polyterra.filament, errata: [bed, modulus, unplaced, unfetched] });
  const print = within(await screen.findByRole("region", { name: "Print settings" }));
  const datasheet = within(screen.getByRole("region", { name: "Datasheet" }));
  const notes = datasheet.getAllByRole("listitem");
  expect(notes).toHaveLength(4);
  expect(print.getByRole("link", { name: "1" }).getAttribute("href")).toBe(`#${notes[0]?.id}`);
  expect(datasheet.getByRole("link", { name: "2" }).getAttribute("href")).toBe(`#${notes[1]?.id}`);
  expect(datasheet.getAllByRole("link", { name: "Open the sheet ↗" }).map((link) => link.getAttribute("href"))).toEqual(
    [sheet, sheet, sheet, sheet],
  );
});

test("a value held back along Z is marked beside an undirected result the catalog kept", async () => {
  await show({ ...polyterra.filament, datasheet: [result("tensile_modulus", null, 2000, "MPa")], errata: [modulus] });
  const datasheet = within(await screen.findByRole("region", { name: "Datasheet" }));
  const note = datasheet.getByRole("listitem");
  expect(within(datasheet.getByRole("cell")).getByRole("link", { name: "1" }).getAttribute("href")).toBe(`#${note.id}`);
  expect(datasheet.getAllByRole("columnheader").map((header) => header.textContent?.trim())).toEqual([
    "Mechanical",
    "Other",
  ]);
});

test("a held-back mark shows its source tooltip on focus or pointer hover", async () => {
  await show({ ...polyterra.filament, errata: [bed] });
  const print = await screen.findByRole("region", { name: "Print settings" });
  const mark = within(print).getByRole("link", { name: "1" });
  const tooltip = document.getElementById(mark.getAttribute("aria-describedby") ?? "");
  const wrapper = mark.parentElement;
  if (!tooltip || !wrapper) throw new Error("Expected the held-back mark's associated tooltip");
  expect(tooltip.hasAttribute("data-open")).toBe(false);
  fireEvent.focusIn(mark);
  expect(tooltip.hasAttribute("data-open")).toBe(true);
  fireEvent.focusOut(mark);
  expect(tooltip.hasAttribute("data-open")).toBe(false);
  fireEvent.mouseEnter(wrapper);
  expect(tooltip.hasAttribute("data-open")).toBe(true);
  fireEvent.mouseLeave(wrapper);
  expect(tooltip.hasAttribute("data-open")).toBe(false);
});

test.each([bed, unplaced])(
  "the list shows only the part it has: placed notes, or statements not placed (%p)",
  async (erratum) => {
    await show({ ...polyterra.filament, errata: [erratum] });
    const sheet = within(await screen.findByRole("region", { name: "Datasheet" }));
    expect(sheet.getAllByRole("list")).toHaveLength(1);
    expect(sheet.getAllByRole("listitem")).toHaveLength(1);
    expect(screen.queryByRole("link", { name: "1" })?.getAttribute("href") ?? null).toBe(
      erratum.property ? `#${sheet.getByRole("listitem").id}` : null,
    );
  },
);

test("a filament with none has no marks and no list", async () => {
  await show();
  const datasheet = within(await screen.findByRole("region", { name: "Datasheet" }));
  expect(datasheet.queryByRole("list")).toBeNull();
  expect(screen.queryByRole("tooltip", { hidden: true })).toBeNull();
  expect(terms(screen.getByRole("region", { name: "Material" }))).toEqual([
    "Density",
    "Glass transition",
    "Melting point",
    "Diameter",
    "Shore hardness",
  ]);
});

test("a filament the catalog does not have says so", async () => {
  await mount("filament-filament-detail", {}, { attributes: { "record-id": "gone" } });
  await screen.findByRole("heading", { name: "Filament not found" });
  expect(screen.getByRole("link", { name: "← Catalog" }).getAttribute("href")).toBe(catalog);
});

test.each(["/filament/wrong", "/filament/catalog/%E0%A4"])(
  "an unknown or invalid Filament address (%s) is not found",
  async (path) => {
    await open(path);
    await screen.findByRole("heading", { name: "Page not found" });
    expect(screen.getByRole("link", { name: "Go to my spools" }).getAttribute("href")).toBe("/filament/spools");
  },
);

test("says it is loading until the filament arrives", async () => {
  const pending = Promise.withResolvers<{ body: unknown }>();
  await mount(
    "filament-filament-detail",
    {
      [DETAIL]: () => pending.promise,
      [SHELF]: { body: shelf },
    },
    { attributes: { "record-id": id } },
  );
  await screen.findByRole("status");
  pending.resolve({ body: polyterra });
  await screen.findByRole("heading", { level: 1, name: "PolyTerra PLA" });
  expect(screen.queryByRole("status")).toBeNull();
});
