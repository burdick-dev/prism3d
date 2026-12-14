import { describe, expect, test } from "bun:test";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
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

  test("the data sheet carries its results and the links to the data and safety sheets", async () => {
    window.history.replaceState(null, "", "/filament/catalog/polymaker-polyterra-pla");
    fakeApi({ [DETAIL]: { body: polyterra }, [SHELF]: { body: shelf } });
    render(<FilamentApp />);

    const datasheet = await screen.findByRole("region", { name: "Datasheet" });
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
    expect(within(yours).getByRole("link", { name: "Aqua Blue" }).getAttribute("href")).toBe("/filament/spools/12");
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
      drying: { temperature: 55, hours: null },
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
          drying_hours: { ...typeValue, default: { min: 6, max: 6 }, usual: { min: 4, max: 8 } },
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
    expect(tile(settings, "Dry")).toEqual(["55 °C · 6 h", "Default for PLA · example.com ↗"]);
    const dry = within(settings).getByText("Dry").parentElement as HTMLElement;
    expect(within(dry).getByRole("link", { name: "example.com ↗" }).getAttribute("href")).toBe(
      "https://example.com/pla-guide",
    );
    // A property the type has no value for keeps the filament's own alone.
    expect(tile(screen.getByRole("region", { name: "Material" }), "Density")).toEqual([
      "1.32 g/cm³",
      "Open Filament DB",
    ]);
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
    expect(screen.getByRole("heading", { level: 1, name: "PolyTerra PLA" })).toBeTruthy();
    expect(screen.queryByText("Loading…")).toBeNull();
  });
});
