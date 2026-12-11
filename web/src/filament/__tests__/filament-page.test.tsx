import { describe, expect, test } from "bun:test";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import { card, overview, page, polyterra } from "./fixtures";

const DETAIL = "GET /api/filament/catalogue/filaments/polymaker-polyterra-pla";

describe("a filament's page", () => {
  test("a card opens the filament's page, and Back and its back link return to the catalogue", async () => {
    const user = userEvent.setup();
    window.history.replaceState(null, "", "/filament/catalogue?material=PLA");
    fakeApi({
      "GET /api/filament/catalogue": { body: overview },
      "GET /api/filament/catalogue/filaments": { body: page([card("polymaker-polyterra-pla", "PolyTerra PLA")]) },
      [DETAIL]: { body: polyterra },
    });
    render(<FilamentApp />);

    await user.click(await screen.findByRole("link", { name: "PolyTerra PLA" }));
    // Keyboard and screen-reader users start at the page they opened, after Back as well.
    const opened = await screen.findByRole("heading", { level: 1, name: "PolyTerra PLA" });
    await waitFor(() => expect(document.activeElement).toBe(opened));
    expect(window.location.pathname).toBe("/filament/catalogue/polymaker-polyterra-pla");

    await act(async () => window.history.back());
    const catalogue = await screen.findByRole("heading", { level: 1, name: "Filament" });
    expect(document.activeElement).toBe(catalogue);
    expect(window.location.search).toBe("?material=PLA");

    await user.click(await screen.findByRole("link", { name: "PolyTerra PLA" }));
    await user.click(await screen.findByRole("link", { name: "← Catalogue" }));
    expect(window.location.pathname).toBe("/filament/catalogue");
  });

  test("shows each colour with what you own of it, the print settings and where to buy it", async () => {
    window.history.replaceState(null, "", "/filament/catalogue/polymaker-polyterra-pla");
    fakeApi({ [DETAIL]: { body: polyterra } });
    render(<FilamentApp />);

    expect(await screen.findByText("Polymaker")).toBeTruthy();
    expect(screen.getByText("PLA · 1.75 mm · 2 colours")).toBeTruthy();
    expect(screen.getByRole("link", { name: "Data sheet" }).getAttribute("href")).toBe(
      "https://example.com/polyterra.pdf",
    );

    const colours = within(screen.getByRole("region", { name: "Colours" })).getAllByRole("listitem");
    expect(colours.map((item) => item.textContent)).toEqual(["Charcoal BlackTD 1.5 · You own 1", "Cotton White"]);

    const settings = screen.getByRole("region", { name: "Print settings" });
    expect(within(settings).getByText("Nozzle").nextElementSibling?.textContent).toBe("190–230 °C");
    expect(within(settings).getByText("Dry").nextElementSibling?.textContent).toBe("55 °C for 6 h");
    expect(within(settings).getByText("Density").nextElementSibling?.textContent).toBe("1.32 g/cm³");

    const sizes = screen.getByRole("region", { name: "Sizes" });
    expect(within(sizes).getByText("1 kg spool")).toBeTruthy();
    expect(within(sizes).getByText("Empty spool weighs 145 g")).toBeTruthy();
    expect(within(sizes).getByRole("link", { name: "Buy at Polymaker ↗" }).getAttribute("href")).toBe(
      "https://example.com/buy/black",
    );
  });

  test("a filament the catalogue does not have says so", async () => {
    window.history.replaceState(null, "", "/filament/catalogue/gone");
    fakeApi({});
    render(<FilamentApp />);

    expect(await screen.findByRole("heading", { name: "Filament not found" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "← Catalogue" })).toBeTruthy();
  });

  test("an address outside the app's pages is not found", async () => {
    window.history.replaceState(null, "", "/filament/elsewhere");
    fakeApi({});
    render(<FilamentApp />);

    expect(screen.getByRole("heading", { name: "Page not found" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "Go to the catalogue" }).getAttribute("href")).toBe("/filament/catalogue");
  });

  test("an address with a broken escape is not found, and asks for nothing", async () => {
    window.history.replaceState(null, "", "/filament/catalogue/%E0%A4");
    const api = fakeApi({});
    render(<FilamentApp />);

    expect(screen.getByRole("heading", { name: "Page not found" })).toBeTruthy();
    expect(api.sent("GET", "/api/filament/catalogue/filaments/%E0%A4")).toHaveLength(0);
  });

  test("says it is loading until the filament arrives", async () => {
    let arrive: (reply: { body: unknown }) => void = () => {};
    window.history.replaceState(null, "", "/filament/catalogue/polymaker-polyterra-pla");
    fakeApi({ [DETAIL]: () => new Promise((resolve) => (arrive = resolve)) });
    render(<FilamentApp />);

    expect(await screen.findByText("Loading…")).toBeTruthy();
    expect(screen.getByRole("link", { name: "← Catalogue" })).toBeTruthy();
    await act(async () => arrive({ body: polyterra }));
    expect(screen.getByRole("heading", { level: 1, name: "PolyTerra PLA" })).toBeTruthy();
    expect(screen.queryByText("Loading…")).toBeNull();
  });
});
