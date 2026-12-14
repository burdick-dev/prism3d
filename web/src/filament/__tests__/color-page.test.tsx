import { describe, expect, test } from "bun:test";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { Shelf } from "../data/spools";
import { charcoalPage, polyterra } from "./fixtures";
import { listed, shelf } from "./spool-fixtures";

const DETAIL = "GET /api/filament/catalog/filaments/polymaker-polyterra-pla";
const COLOR = "GET /api/filament/catalog/colors/polyterra-black";
const SHELF = "GET /api/filament/spools";
const black = { id: "polyterra-black", name: "Charcoal Black", hex: "#1B1B1B", hexes: [], transmission_distance: 1.5 };

/** One spool of Charcoal Black on the shelf. */
const mine: Shelf = {
  ...shelf,
  groups: [
    { filament: shelf.groups[0]?.filament ?? null, spools: [listed("G7QXA", "Charcoal Black", { color: black })] },
  ],
};

describe("a color's page", () => {
  test("a color on its filament's page opens it, with its swatches and codes and their catalogs", async () => {
    const user = userEvent.setup();
    window.history.replaceState(null, "", "/filament/catalog/polymaker-polyterra-pla");
    fakeApi({ [DETAIL]: { body: polyterra }, [COLOR]: { body: charcoalPage }, [SHELF]: { body: mine } });
    render(<FilamentApp />);

    await user.click(await screen.findByRole("link", { name: "Charcoal Black" }));
    const heading = await screen.findByRole("heading", { level: 1, name: "Charcoal Black" });
    await waitFor(() => expect(document.activeElement).toBe(heading));
    expect(window.location.pathname).toBe("/filament/catalog/colors/polyterra-black");
    expect(screen.getByText("Polymaker PolyTerra PLA")).toBeTruthy();
    expect(screen.getByText("PLA · 1.75 mm · #1B1B1B · TD 1.5 · You own 1")).toBeTruthy();
    expect(screen.getByRole("link", { name: "Add a spool" }).getAttribute("href")).toBe(
      "/filament/spools/new?filament=polymaker-polyterra-pla&color=polyterra-black",
    );

    const card = screen.getByRole("region", { name: "Color" });
    expect(within(card).getByText("Lab").nextElementSibling?.textContent).toBe("10.2, −0.4, 0.3OpenPrintTag");
    expect(within(card).getByRole("img", { name: "Swatch, front of Charcoal Black" }).getAttribute("src")).toBe(
      "https://filamentcolors.xyz/media/front.jpg",
    );
    expect(within(card).queryByText("Swatch, back")).toBeNull();
    expect(within(card).getAllByRole("link", { name: "FilamentColors.xyz" })[0]?.getAttribute("href")).toBe(
      "https://filamentcolors.xyz/swatch/42/",
    );
  });

  test("shows each size's codes, your spools of the color, and its nozzle and bed", async () => {
    const user = userEvent.setup();
    window.history.replaceState(null, "", "/filament/catalog/colors/polyterra-black");
    fakeApi({ [DETAIL]: { body: polyterra }, [COLOR]: { body: charcoalPage }, [SHELF]: { body: mine } });
    render(<FilamentApp />);

    const product = await screen.findByRole("region", { name: "Product details" });
    const rows = within(product)
      .getAllByRole("row")
      .map((row) => row.textContent);
    expect(rows).toEqual([
      "SizeSKUGTIN / EANEmpty spool",
      "1 kg spoolPA020016938936716204145 g",
      "1 kg refillPA02101——",
    ]);
    expect(within(product).getByRole("link", { name: "Buy at 3DJake ↗" })).toBeTruthy();

    const yours = await screen.findByRole("region", { name: "Your spools of this color" });
    expect(within(yours).getByText("1 spool")).toBeTruthy();
    expect(within(yours).getByRole("link", { name: "Charcoal Black" }).getAttribute("href")).toBe(
      "/filament/spools/G7QXA",
    );

    const settings = screen.getByRole("region", { name: "Print settings" });
    const terms = within(settings)
      .getAllByRole("term")
      .map((term) => term.textContent);
    expect(terms).toEqual(["Nozzle", "Bed"]);
    await user.click(within(settings).getByRole("link", { name: "All settings on PolyTerra PLA →" }));
    expect(window.location.pathname).toBe("/filament/catalog/polymaker-polyterra-pla");
  });

  test("a color you have no spools of shows no spools card, and its back link opens the filament", async () => {
    const user = userEvent.setup();
    window.history.replaceState(null, "", "/filament/catalog/colors/polyterra-black");
    fakeApi({ [COLOR]: { body: { ...charcoalPage, owned: 0 } }, [SHELF]: { body: shelf } });
    render(<FilamentApp />);

    expect(await screen.findByText("PLA · 1.75 mm · #1B1B1B · TD 1.5")).toBeTruthy();
    expect(screen.queryByRole("region", { name: "Your spools of this color" })).toBeNull();
    await user.click(screen.getByRole("link", { name: "← PolyTerra PLA" }));
    expect(window.location.pathname).toBe("/filament/catalog/polymaker-polyterra-pla");
  });

  test("a color the catalog does not have says so", async () => {
    window.history.replaceState(null, "", "/filament/catalog/colors/gone");
    fakeApi({});
    render(<FilamentApp />);

    expect(await screen.findByRole("heading", { name: "Color not found" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "← Catalog" })).toBeTruthy();
  });
});
