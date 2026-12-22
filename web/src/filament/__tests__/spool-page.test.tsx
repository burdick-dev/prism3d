import { describe, expect, test } from "bun:test";
import { fireEvent, render, screen, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { FilamentApp } from "../app";
import type { Spool } from "../data/spools";
import { polyterra } from "./fixtures";
import { spool12 } from "./spool-fixtures";

function open(spool: Spool | null, address = "/filament/spools/K7Q2M", routes: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", address);
  fakeApi({ "GET /api/filament/spools/K7Q2M": spool ? { body: spool } : { status: 404 }, ...routes });
  render(<FilamentApp />);
}

const terms = (region: HTMLElement) =>
  within(region)
    .getAllByRole("term")
    .map((term) => `${term.textContent}: ${term.nextSibling?.textContent}`);

describe("one spool", () => {
  test("shows the spool's color, what is left of it, where it is and what it cost", async () => {
    open(spool12);

    expect(await screen.findByRole("heading", { level: 1, name: "Aqua Blue" })).toBeTruthy();
    expect(screen.getByText("Spool K7Q2M")).toBeTruthy();
    expect(screen.getByText("In a printer")).toBeTruthy();
    const paragraphs = screen.getAllByRole("paragraph").map((paragraph) => paragraph.textContent);
    expect(nth(paragraphs, 1)).toBe("Polymaker PolyTerra PLA · PLA · 1.75 mm · #5EBDDB · TD 1.5");
    expect(screen.getByRole("link", { name: "Polymaker PolyTerra PLA" }).getAttribute("href")).toBe(
      "/filament/catalog/colors/aqua",
    );
    expect(screen.getByRole("link", { name: "← My spools" })).toBeTruthy();

    const weight = screen.getByRole("region", { name: "Weight" });
    expect(within(weight).getByText("640 g").parentElement?.textContent).toBe("640 g left of 1,000 g · 64%");
    expect(terms(weight)).toEqual(["Net when new: 1,000 g", "Empty spool: 145 g", "Used: 360 g", "Length left: 202 m"]);

    expect(
      within(screen.getByRole("region", { name: "Where it is" })).getByText("H2D Workshop A, position 2"),
    ).toBeTruthy();
    const details = screen.getByRole("region", { name: "Purchase details" });
    expect(terms(details)).toEqual([
      "Price: $24.99",
      "Purchased on: Dec 1, 2026",
      "Purchased from: Polymaker",
      "Purchase order number: 112-4471",
      "Amount purchased: 1 kg",
      "Cost per kg: $24.99",
      "Purchased as: Spool",
      "Lot: PM2411-07",
    ]);
    expect(within(details).getByText("Strings a little above 220 °C.")).toBeTruthy();

    // Its prints and drying are its history (Figma 143:2129); the changes made to it are not listed.
    expect(screen.queryByRole("region", { name: "History" })).toBeNull();
  });

  test("shows the data sheet results its own copy holds, with the catalog's sheet links", async () => {
    open(spool12, "/filament/spools/K7Q2M", {
      "GET /api/filament/catalog/filaments/polymaker-polyterra-pla": { body: polyterra },
    });

    const datasheet = await screen.findByRole("region", { name: "Datasheet" });
    expect(within(datasheet).getByRole("columnheader", { name: "Mechanical" })).toBeTruthy();
    const tensile = within(datasheet).getByRole("row", { name: /Tensile strength/ });
    expect(within(tensile).getByText("55 MPa")).toBeTruthy();
    expect(within(datasheet).queryByText("52 MPa")).toBeNull();
    // The results show at once; the sheet links follow once the catalog page is read.
    expect((await within(datasheet).findByRole("link", { name: "Data sheet" })).getAttribute("href")).toBe(
      "https://example.com/polyterra.pdf",
    );
  });

  test("shows its copied results when the catalog no longer has the filament, without sheet links", async () => {
    open(spool12, "/filament/spools/K7Q2M", {
      "GET /api/filament/catalog/filaments/polymaker-polyterra-pla": { status: 404, body: { error: "Not found" } },
    });

    const datasheet = await screen.findByRole("region", { name: "Datasheet" });
    const tensile = within(datasheet).getByRole("row", { name: /Tensile strength/ });
    expect(within(tensile).getByText("55 MPa")).toBeTruthy();
    expect(within(datasheet).queryByRole("link", { name: "Data sheet" })).toBeNull();
  });

  test("goes back to Printers when it was added from a printer's slot", async () => {
    open(spool12, "/filament/spools/K7Q2M?from=printers");

    await screen.findByRole("heading", { level: 1, name: "Aqua Blue" });
    const printers = screen.getByRole("link", { name: "← Printers" });
    expect(printers.getAttribute("href")).toBe("/");
    // Left to the browser: the filament app does not take the click.
    expect(fireEvent.click(printers)).toBe(true);
  });

  test("a used-up spool says so", async () => {
    open({ ...spool12, remaining_grams: 0, archived_at: "2026-12-10T12:00:00Z", archive_reason: null });

    expect(await screen.findByText("Used up", { selector: ".status-pill" })).toBeTruthy();
    expect(screen.getByText("Used up on Dec 10, 2026")).toBeTruthy();
    expect(within(screen.getByRole("region", { name: "Where it is" })).getByText("Nowhere: used up")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Update weight" })).toBeNull();
    expect(screen.queryByRole("form", { name: "Update weight" })).toBeNull();
  });

  test("a code typed in lower case opens the spool, shown in capitals", async () => {
    open(spool12, "/filament/spools/k7q2m");

    expect(await screen.findByRole("heading", { level: 1, name: "Aqua Blue" })).toBeTruthy();
    expect(screen.getByText("Spool K7Q2M")).toBeTruthy();
  });

  test("an unknown code is not found", async () => {
    open(null);

    expect(await screen.findByRole("heading", { level: 1, name: "Spool not found" })).toBeTruthy();
    expect(screen.getByText("No spool has the code K7Q2M.")).toBeTruthy();
  });
});
