import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, cleanup, render, screen, waitFor, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { Erratum } from "../data/catalog";
import { card, overview, page, polyterra } from "./fixtures";
import { shelf } from "./spool-fixtures";

const DETAIL = "GET /api/filament/catalog/filaments/polymaker-polyterra-pla";
const SHELF = "GET /api/filament/spools";

/** A setting tile's value and the catalog it names. */
function tile(card: HTMLElement, label: string): (string | null | undefined)[] {
  const value = within(card).getByText(label).nextElementSibling;
  return [value?.textContent, value?.nextElementSibling?.textContent];
}

describe("a filament's page", () => {
  test("a card opens the filament's page, and Back and its back link return to the catalog", async () => {
    const user = userEvent.setup();
    window.history.replaceState(null, "", "/filament/catalog?material=PLA");
    fakeApi({
      "GET /api/filament/catalog": { body: overview },
      "GET /api/filament/catalog/filaments": { body: page([card("polymaker-polyterra-pla", "PolyTerra PLA")]) },
      [DETAIL]: { body: polyterra },
    });
    render(<FilamentApp />);

    await user.click(await screen.findByRole("link", { name: "PolyTerra PLA" }));
    // Keyboard and screen-reader users start at the page they opened, after Back as well.
    const opened = await screen.findByRole("heading", { level: 1, name: "PolyTerra PLA" });
    await waitFor(() => expect(document.activeElement).toBe(opened));
    expect(window.location.pathname).toBe("/filament/catalog/polymaker-polyterra-pla");

    await act(async () => window.history.back());
    const catalog = await screen.findByRole("heading", { level: 1, name: "Filament" });
    expect(document.activeElement).toBe(catalog);
    expect(window.location.search).toBe("?material=PLA");

    await user.click(await screen.findByRole("link", { name: "PolyTerra PLA" }));
    await user.click(await screen.findByRole("link", { name: "← Catalog" }));
    expect(window.location.pathname).toBe("/filament/catalog");
  });

  test("shows each color with what you own of it, the settings with their catalogs, and where to buy it", async () => {
    window.history.replaceState(null, "", "/filament/catalog/polymaker-polyterra-pla");
    fakeApi({ [DETAIL]: { body: polyterra }, [SHELF]: { body: shelf } });
    render(<FilamentApp />);

    expect(await screen.findByText("Polymaker")).toBeTruthy();
    expect(screen.getByText("PLA · 1.75 mm ± 0.02 · 2 colors")).toBeTruthy();
    expect(screen.getByRole("link", { name: "Add a spool" }).getAttribute("href")).toBe(
      "/filament/spools/new?filament=polymaker-polyterra-pla&color=polyterra-black",
    );

    const colors = within(screen.getByRole("region", { name: "Colors" })).getAllByRole("listitem");
    expect(colors.map((item) => item.textContent)).toEqual(["Charcoal BlackTD 1.5 · You own 1", "Cotton White"]);

    const settings = screen.getByRole("region", { name: "Print settings" });
    expect(tile(settings, "Nozzle")).toEqual(["190–230 °C", "Open Filament DB"]);
    expect(tile(settings, "Dry")).toEqual(["55 °C · 6 h", "Open Filament DB"]);
    expect(tile(settings, "Max flow")).toEqual(["21 mm³/s", "OpenPrintTag"]);
    expect(tile(settings, "Enclosure")).toEqual(["Not needed", "Open Filament DB"]);
    // PLA needs no heated chamber, by the catalog's table.
    expect(tile(settings, "Chamber")).toEqual(["Not needed", "Default for PLA · example.com ↗"]);
    expect(tile(settings, "Print speed")).toEqual(["—", "No catalog has it"]);

    const material = screen.getByRole("region", { name: "Material" });
    expect(tile(material, "Density")).toEqual(["1.32 g/cm³", "Open Filament DB"]);
    expect(tile(material, "Diameter")).toEqual(["± 0.02 mm", "Open Filament DB"]);

    const sizes = screen.getByRole("region", { name: "Sizes" });
    expect(within(sizes).getByText("1 kg spool")).toBeTruthy();
    expect(within(sizes).getByRole("link", { name: "Buy at Polymaker ↗" }).getAttribute("href")).toBe(
      "https://example.com/buy/black",
    );
  });

  test("the data sheet follows Colors, with results and links to the data and safety sheets", async () => {
    window.history.replaceState(null, "", "/filament/catalog/polymaker-polyterra-pla");
    fakeApi({ [DETAIL]: { body: polyterra }, [SHELF]: { body: shelf } });
    render(<FilamentApp />);

    const datasheet = await screen.findByRole("region", { name: "Datasheet" });
    const headings = screen.getAllByRole("heading", { level: 2 }).map((heading) => heading.textContent);
    expect(headings.slice(0, 3)).toEqual(["Colors", "Datasheet", "Print settings"]);
    expect(within(datasheet).getByText("From Polymaker's technical data sheet · Open Filament DB")).toBeTruthy();
    expect(within(datasheet).getByRole("link", { name: "Data sheet" }).getAttribute("href")).toBe(
      "https://example.com/polyterra.pdf",
    );
    expect(within(datasheet).getByRole("link", { name: "Safety sheet" }).getAttribute("href")).toBe(
      "https://example.com/polyterra-sds.pdf",
    );
    const tensile = within(datasheet).getByRole("rowheader", { name: "Tensile strength" }).closest("tr");
    expect(tensile?.textContent).toBe("Tensile strength52 MPa30 MPa");
    // The page header no longer carries the sheets.
    expect(screen.getAllByRole("link", { name: "Data sheet" })).toHaveLength(1);
  });

  test("lists your spools of the filament, each opening its spool", async () => {
    window.history.replaceState(null, "", "/filament/catalog/polymaker-polyterra-pla");
    fakeApi({ [DETAIL]: { body: polyterra }, [SHELF]: { body: shelf } });
    render(<FilamentApp />);

    const yours = await screen.findByRole("region", { name: "Your spools" });
    expect(within(yours).getByText("2 spools")).toBeTruthy();
    expect(within(yours).getByRole("link", { name: "Aqua Blue" }).getAttribute("href")).toBe("/filament/spools/K7Q2M");
    expect(within(yours).queryByText("Prusa Orange")).toBeNull();
  });
});

describe("a filament's type", () => {
  test("a setting the filament lacks comes from its type, and an unusual one is marked", async () => {
    const typeValue = polyterra.filament.type?.values.nozzle;
    if (!typeValue) throw new Error("the fixture's type has a nozzle");
    const filament = {
      ...polyterra.filament,
      material: "PLA+",
      nozzle: { min: 250, max: 250 },
      bed: null,
      drying: { temperature: 80, hours: null },
      density: 1.6,
      type: {
        ...(polyterra.filament.type as NonNullable<typeof polyterra.filament.type>),
        values: {
          ...polyterra.filament.type?.values,
          bed: {
            ...typeValue,
            default: { min: 50, max: 60 },
            usual: { min: 25, max: 80 },
            source: "catalog",
            url: null,
            count: 54,
          },
          print_speed: { ...typeValue, default: { min: 40, max: 200 }, source: "catalog", url: null, count: 1 },
          drying_temp: { ...typeValue, default: { min: 50, max: 50 }, usual: { min: 45, max: 60 } },
          drying_hours: { ...typeValue, default: { min: 6, max: 6 }, usual: { min: 4, max: 8 } },
          density: { ...typeValue, default: { min: 1.24, max: 1.24 }, usual: { min: 1.1, max: 1.4 } },
        },
      },
    } satisfies typeof polyterra.filament;
    window.history.replaceState(null, "", "/filament/catalog/polymaker-polyterra-pla");
    fakeApi({ [DETAIL]: { body: { ...polyterra, filament } }, [SHELF]: { body: shelf } });
    render(<FilamentApp />);

    const settings = await screen.findByRole("region", { name: "Print settings" });
    expect(screen.getByText("PLA+ · 1.75 mm ± 0.02 · 2 colors · type PLA")).toBeTruthy();
    const nozzle = within(settings).getByText("Nozzle").parentElement;
    expect(nozzle?.textContent).toBe("Nozzle250 °COpen Filament DB⚠ Unusual for PLA: usually 190–230 °C");
    expect(nozzle?.className).toBe("unusual");
    expect(tile(settings, "Bed")).toEqual(["50–60 °C", "Default for PLA · 54 filaments"]);
    expect(within(settings).getByText("Bed").parentElement?.className).toBe("from-type");
    expect(tile(settings, "Print speed")).toEqual(["40–200 mm/s", "Default for PLA · 1 filament"]);
    // The maker's temperature keeps its catalog; the hours name theirs. Both outlines apply.
    const dry = within(settings).getByText("Dry").parentElement as HTMLElement;
    expect(dry.textContent).toBe(
      "Dry80 °C · 6 hOpen Filament DB · Hours: Default for PLA · example.com ↗⚠ Unusual for PLA: usually 45–60 °C",
    );
    expect(dry.className).toBe("from-type unusual");
    expect(within(dry).getByRole("link", { name: "example.com ↗" }).getAttribute("href")).toBe(
      "https://example.com/pla-guide",
    );
    // A single value's usual range reads whole.
    const material = screen.getByRole("region", { name: "Material" });
    expect(within(material).getByText("Density").parentElement?.textContent).toBe(
      "Density1.6 g/cm³Open Filament DB⚠ Unusual for PLA: usually 1.1–1.4 g/cm³",
    );
  });
  test("drying with both halves from the type names each half's source", async () => {
    const typeValue = polyterra.filament.type?.values.nozzle;
    if (!typeValue) throw new Error("the fixture's type has a nozzle");
    const filament = {
      ...polyterra.filament,
      drying: null,
      type: {
        ...(polyterra.filament.type as NonNullable<typeof polyterra.filament.type>),
        values: {
          drying_temp: { ...typeValue, default: { min: 50, max: 50 }, usual: null },
          drying_hours: {
            ...typeValue,
            default: { min: 8, max: 8 },
            usual: null,
            source: "catalog",
            url: null,
            count: 12,
          },
        },
      },
    } satisfies typeof polyterra.filament;
    window.history.replaceState(null, "", "/filament/catalog/polymaker-polyterra-pla");
    fakeApi({ [DETAIL]: { body: { ...polyterra, filament } }, [SHELF]: { body: shelf } });
    render(<FilamentApp />);

    const settings = await screen.findByRole("region", { name: "Print settings" });
    const dry = within(settings).getByText("Dry").parentElement as HTMLElement;
    expect(tile(settings, "Dry")).toEqual([
      "50 °C · 8 h",
      "Temperature: Default for PLA · example.com ↗ · Hours: Default for PLA · 12 filaments",
    ]);
    expect(dry.className).toBe("from-type");
    expect(
      within(dry)
        .getAllByRole("link")
        .map((link) => link.getAttribute("href")),
    ).toEqual(["https://example.com/pla-guide"]);
  });
});

describe("a filament's glass transition and melting point", () => {
  test("come from the data sheet, or else its type", async () => {
    const type = polyterra.filament.type;
    const typeValue = type?.values.nozzle;
    if (!type || !typeValue) throw new Error("the fixture's type has a nozzle");
    const glass = { ...typeValue, default: { min: 60, max: 60 }, usual: { min: 55, max: 65 } };
    const show = async (datasheet: typeof polyterra.filament.datasheet, values: typeof type.values) => {
      cleanup();
      const filament = { ...polyterra.filament, datasheet, type: { ...type, values } };
      window.history.replaceState(null, "", "/filament/catalog/polymaker-polyterra-pla");
      fakeApi({ [DETAIL]: { body: { ...polyterra, filament } }, [SHELF]: { body: shelf } });
      render(<FilamentApp />);
      return await screen.findByRole("region", { name: "Material" });
    };

    // The sheet's own result names the catalog it came from, and is marked when unusual.
    const measured = {
      property: "glass_transition",
      direction: null,
      value: 70,
      plus_minus: null,
      low: null,
      high: null,
      approximate: false,
      made: null,
      unit: "°C",
      standard: null,
      source: "maker" as const,
    };
    const own = await show([measured], { glass_transition: glass });
    expect(within(own).getByText("Glass transition").parentElement?.textContent).toBe(
      "Glass transition70 °CMaker's data sheet⚠ Unusual for PLA: usually 55–65 °C",
    );
    expect(tile(own, "Melting point")).toEqual(["—", "No catalog has it"]);

    // Without one the type's default fills in; a plastic that does not melt says so.
    const melting = { ...typeValue, default: null, usual: null };
    const filled = await show([], { glass_transition: glass, melting_temperature: melting });
    expect(tile(filled, "Glass transition")).toEqual(["60 °C", "Default for PLA · example.com ↗"]);
    expect(tile(filled, "Melting point")).toEqual(["None", "Default for PLA · example.com ↗"]);
  });
});

describe("a filament's page, with levels from its type", () => {
  test("an enclosure and drying the filament leaves out come from its type, naming it", async () => {
    const typeValue = polyterra.filament.type?.values.nozzle;
    if (!typeValue) throw new Error("the fixture's type has a nozzle");
    const notNeeded = { ...typeValue, default: null, usual: null };
    const filament = {
      ...polyterra.filament,
      enclosure: null,
      drying: null,
      type: {
        ...(polyterra.filament.type as NonNullable<typeof polyterra.filament.type>),
        values: {
          enclosure: { ...notNeeded, source: "catalog", url: null, count: 9, level: "recommended" },
          drying_temp: notNeeded,
          drying_hours: notNeeded,
        },
      },
    } satisfies typeof polyterra.filament;
    window.history.replaceState(null, "", "/filament/catalog/polymaker-polyterra-pla");
    fakeApi({ [DETAIL]: { body: { ...polyterra, filament } }, [SHELF]: { body: shelf } });
    render(<FilamentApp />);

    const settings = await screen.findByRole("region", { name: "Print settings" });
    expect(tile(settings, "Enclosure")).toEqual(["Recommended", "Default for PLA · 9 filaments"]);
    expect(within(settings).getByText("Enclosure").parentElement?.className).toBe("from-type");
    expect(tile(settings, "Dry")).toEqual(["Not needed", "Default for PLA · example.com ↗"]);
  });
});

const sheet = "https://example.com/polyterra.pdf";
/** A value of each kind held back from PolyTerra's sheet: a print setting, a data sheet result, and
 * a statement the catalog could not place; and the sheet itself, not fetched when last checked. */
const errata: Erratum[] = [
  {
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
  },
  {
    source: "maker",
    url: sheet,
    property: "tensile_modulus",
    direction: "Z",
    value: 1230,
    plus_minus: 1430,
    unit: "MPa",
    quote: "Tensile modulus (Z) ISO 527 1230 ± 1430 MPa",
    reason: "its reader doubts the pieces were printed",
    kind: "doubted",
  },
  {
    source: "maker",
    url: sheet,
    property: null,
    direction: null,
    value: null,
    plus_minus: null,
    unit: null,
    quote: "Elongation at break ISO 527 > 650 %",
    reason: "a bound, not one exact result",
    kind: "excluded_by_rule",
  },
  {
    source: "maker",
    url: sheet,
    property: null,
    direction: null,
    value: null,
    plus_minus: null,
    unit: null,
    quote: null,
    reason: "not fetched: HTTP 404; the values read from it on 2026-12-01 are kept",
    kind: "not_fetched",
  },
];

describe("values held back from a filament's sheets", () => {
  test("each is marked where its property is shown, and listed under the data sheet", async () => {
    window.history.replaceState(null, "", "/filament/catalog/polymaker-polyterra-pla");
    fakeApi({
      [DETAIL]: { body: { ...polyterra, filament: { ...polyterra.filament, errata } } },
      [SHELF]: { body: shelf },
    });
    render(<FilamentApp />);

    const settings = await screen.findByRole("region", { name: "Print settings" });
    // The tile keeps the value the catalog took; the held-back one is only a note.
    const bed = within(settings).getByRole("link", { name: "1" });
    expect(bed.getAttribute("href")).toBe("#erratum-1");
    const marked = within(settings)
      .getAllByRole("definition")
      .find((value) => within(value).queryByRole("link", { name: "1" }));
    expect(marked?.textContent).toStartWith("25–60 °C1");
    expect(document.getElementById(bed.getAttribute("aria-describedby") ?? "")?.textContent).toBe(
      "Held back: Bed 160 °CIt failed one of the catalog's checks: 160 is outside 0 to 150.",
    );

    const datasheet = screen.getByRole("region", { name: "Datasheet" });
    const modulus = within(datasheet).getByRole("row", { name: /^Tensile modulus/ });
    expect(modulus.textContent).toStartWith("Tensile modulus——2");
    expect(within(modulus).getByRole("link", { name: "2" }).getAttribute("href")).toBe("#erratum-2");

    const notes = within(datasheet).getAllByRole("listitem");
    expect(notes.map((note) => note.textContent)).toEqual([
      "Bed 160 °C: It failed one of the catalog's checks: 160 is outside 0 to 150. Open the sheet ↗",
      "Tensile modulus (Z) 1230 ± 1430 MPa: The sheet says “Tensile modulus (Z) ISO 527 1230 ± 1430 MPa”. The catalog doubts it: its reader doubts the pieces were printed. Open the sheet ↗",
      "Not placed: The sheet says “Elongation at break ISO 527 > 650 %”. A catalog rule leaves it out: a bound, not one exact result. Open the sheet ↗",
      "The catalog could not fetch the sheet: HTTP 404; the values read from it on 2026-12-01 are kept. Open the sheet ↗",
    ]);
    expect(notes[1]?.id).toBe("erratum-2");
    expect(
      within(notes[0] as HTMLElement)
        .getByRole("link", { name: "Open the sheet ↗" })
        .getAttribute("href"),
    ).toBe(sheet);
  });

  test("a value held back along Z is marked beside an undirected result the catalog kept", async () => {
    const [, modulus] = errata;
    const kept = {
      property: "tensile_modulus",
      direction: null,
      value: 2000,
      plus_minus: null,
      unit: "MPa",
      standard: null,
      source: "maker" as const,
    };
    const filament = { ...polyterra.filament, datasheet: [kept], errata: [modulus as Erratum] };
    window.history.replaceState(null, "", "/filament/catalog/polymaker-polyterra-pla");
    fakeApi({ [DETAIL]: { body: { ...polyterra, filament } }, [SHELF]: { body: shelf } });
    render(<FilamentApp />);

    const datasheet = await screen.findByRole("region", { name: "Datasheet" });
    const row = within(datasheet).getByRole("row", { name: /^Tensile modulus/ });
    const value = within(row).getByRole("cell");
    expect(value.textContent).toStartWith("2000 MPa1");
    expect(within(value).getByRole("link", { name: "1" }).getAttribute("href")).toBe("#erratum-1");
    expect(within(datasheet).queryByRole("columnheader", { name: "X-Y" })).toBeNull();
  });
});

describe("the notes of values held back from a filament's sheets", () => {
  test("the list shows only the part it has: placed notes, or statements not placed", async () => {
    const [placed, , unplaced] = errata;
    for (const [only, items] of [
      [placed, ["Bed 160 °C: It failed one of the catalog's checks: 160 is outside 0 to 150. Open the sheet ↗"]],
      [
        unplaced,
        [
          "Not placed: The sheet says “Elongation at break ISO 527 > 650 %”. A catalog rule leaves it out: a bound, not one exact result. Open the sheet ↗",
        ],
      ],
    ] as const) {
      window.history.replaceState(null, "", "/filament/catalog/polymaker-polyterra-pla");
      fakeApi({
        [DETAIL]: { body: { ...polyterra, filament: { ...polyterra.filament, errata: [only as Erratum] } } },
        [SHELF]: { body: shelf },
      });
      const { unmount } = render(<FilamentApp />);
      const datasheet = await screen.findByRole("region", { name: "Datasheet" });
      expect(
        within(datasheet)
          .getAllByRole("listitem")
          .map((item) => item.textContent),
      ).toEqual([...items]);
      expect(within(datasheet).getAllByRole("list")).toHaveLength(1);
      unmount();
    }
  });

  test("a filament with none has no marks and no list", async () => {
    window.history.replaceState(null, "", "/filament/catalog/polymaker-polyterra-pla");
    fakeApi({ [DETAIL]: { body: polyterra }, [SHELF]: { body: shelf } });
    render(<FilamentApp />);

    const datasheet = await screen.findByRole("region", { name: "Datasheet" });
    expect(within(datasheet).queryByText("Held back from the sheet")).toBeNull();
    expect(screen.queryByRole("link", { name: /^\d+$/ })).toBeNull();
    expect(screen.queryByRole("tooltip", { hidden: true })).toBeNull();
  });
});

describe("an address that names no filament", () => {
  test("a filament the catalog does not have says so", async () => {
    window.history.replaceState(null, "", "/filament/catalog/gone");
    fakeApi({});
    render(<FilamentApp />);

    expect(await screen.findByRole("heading", { name: "Filament not found" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "← Catalog" })).toBeTruthy();
  });

  test("an address outside the app's pages is not found", async () => {
    window.history.replaceState(null, "", "/filament/elsewhere");
    fakeApi({});
    render(<FilamentApp />);

    expect(screen.getByRole("heading", { name: "Page not found" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "Go to my spools" }).getAttribute("href")).toBe("/filament/spools");
  });

  test("an address with a broken escape is not found, and asks for nothing", async () => {
    window.history.replaceState(null, "", "/filament/catalog/%E0%A4");
    const api = fakeApi({});
    render(<FilamentApp />);

    expect(screen.getByRole("heading", { name: "Page not found" })).toBeTruthy();
    expect(api.sent("GET", "/api/filament/catalog/filaments/%E0%A4")).toHaveLength(0);
  });

  test("says it is loading until the filament arrives", async () => {
    let arrive: (reply: { body: unknown }) => void = () => {};
    window.history.replaceState(null, "", "/filament/catalog/polymaker-polyterra-pla");
    fakeApi({ [DETAIL]: () => new Promise((resolve) => (arrive = resolve)) });
    render(<FilamentApp />);

    expect(await screen.findByText("Loading…")).toBeTruthy();
    expect(screen.getByRole("link", { name: "← Catalog" })).toBeTruthy();
    await act(async () => arrive({ body: polyterra }));
    expect(await screen.findByRole("heading", { level: 1, name: "PolyTerra PLA" })).toBeTruthy();
    expect(screen.queryByText("Loading…")).toBeNull();
  });
});
