import { describe, expect, test } from "bun:test";
import { render as guest } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { GlobalWindow } from "happy-dom";
import { render, screen, waitFor, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentScreen } from "../../lit-slice/filament-route";
import { FilamentApp } from "../app";
import { FilamentHost, selfHosted } from "../host";
import { overview } from "./fixtures";
import { ordered, routes } from "./on-order-fixtures";
import { shelf, spool12 } from "./spool-fixtures";

const SHELF = "GET /api/filament/spools";
const empty = {
  attribution: null,
  counts: { spools: 0, in_printers: 0, drying: 0, running_low: 0, used_up: 0, on_order: 0 },
  groups: [],
};

function open(path: string, body: unknown = shelf) {
  window.history.replaceState(null, "", path);
  const api = fakeApi({ [SHELF]: { body }, "GET /api/filament/spools/K7Q2M": { body: spool12 } });
  render(<FilamentApp />);
  return api;
}

const rows = () => screen.getAllByRole("listitem").map((item) => item.textContent);

describe("my spools", () => {
  test("/filament opens my spools, grouped by filament, with the counts", async () => {
    open("/filament");

    const group = await screen.findByRole("region", { name: "Polymaker PolyTerra PLA" });
    expect(window.location.pathname).toBe("/filament/spools");
    expect(screen.getByRole("link", { name: "My spools", current: "page" })).toBeTruthy();
    expect(within(group).getByText("PLA · 1.75 mm")).toBeTruthy();
    expect(within(group).getByText("2 spools")).toBeTruthy();
    expect(rows()).toEqual([
      "Aqua Blue · K7Q2MH2D Workshop A, position 2640 g left",
      "Black · B3XR9Holding210 g left",
      "Prusa Orange · M2FZCShelf A1,000 g left",
    ]);
    // The code follows the color as its own quieter part, not as part of the link.
    const code = within(group).getByText("· K7Q2M");
    expect(code.className).toBe("listed-code");
    expect(within(group).getByRole("link", { name: "Aqua Blue" }).contains(code)).toBe(false);
    for (const count of ["Spools 3", "In printers 1", "In dryers 0", "Running low 1"]) {
      expect(screen.getByRole("button", { name: count })).toBeTruthy();
    }
    expect(screen.getByRole("button", { name: "Spools 3" }).getAttribute("aria-pressed")).toBe("true");
  });

  test("a spool's row opens its page, and its back link returns", async () => {
    const user = userEvent.setup();
    open("/filament/spools");

    await user.click(await screen.findByRole("link", { name: "Aqua Blue" }));
    const heading = await screen.findByRole("heading", { level: 1, name: "Aqua Blue" });
    await waitFor(() => expect(document.activeElement).toBe(heading));
    expect(window.location.pathname).toBe("/filament/spools/K7Q2M");

    await user.click(screen.getByRole("link", { name: "← My spools" }));
    expect(await screen.findByRole("region", { name: "Prusament PETG" })).toBeTruthy();
  });

  test("the search, a material and running low narrow the spools, kept in the address", async () => {
    const user = userEvent.setup();
    open("/filament/spools");

    await user.type(await screen.findByRole("searchbox", { name: "Find a spool" }), "m2fzc");
    expect(rows()).toEqual(["Prusa Orange · M2FZCShelf A1,000 g left"]);
    expect(window.location.search).toBe("?q=m2fzc");

    await user.clear(screen.getByRole("searchbox", { name: "Find a spool" }));
    await user.click(screen.getByRole("button", { name: "PLA" }));
    expect(screen.queryByRole("region", { name: "Prusament PETG" })).toBeNull();

    await user.click(screen.getByRole("button", { name: "Running low · 1" }));
    expect(rows()).toEqual(["Black · B3XR9Holding210 g left"]);
    expect(window.location.search).toBe("?material=PLA&low=true");

    await user.type(screen.getByRole("searchbox", { name: "Find a spool" }), "nothing like it");
    expect(screen.getByText("No spool matches. Try another search.")).toBeTruthy();
  });

  test("with no spools it points to the catalog", async () => {
    open("/filament/spools", empty);

    expect(await screen.findByText("You have no spools yet.")).toBeTruthy();
    expect(screen.getByRole("link", { name: "Find a filament in the catalog to add one" }).getAttribute("href")).toBe(
      "/filament/catalog",
    );
  });

  test("says so when the spools cannot be read", async () => {
    window.history.replaceState(null, "", "/filament/spools");
    fakeApi({ [SHELF]: { status: 500 } });
    render(<FilamentApp />);

    expect((await screen.findByRole("alert")).textContent).toBe(
      "Your spools could not be read. Reload the page to try again.",
    );
  });
});

describe("standalone inventory", () => {
  const start = "Start your filament inventory";
  const standalone = (
    <FilamentHost value={selfHosted}>
      <FilamentScreen />
    </FilamentHost>
  );

  test("the first spool can start in the catalog, an export file or the custom form", async () => {
    const user = userEvent.setup();
    window.history.replaceState(null, "", "/filament");
    fakeApi({
      [SHELF]: { body: empty },
      "GET /api/filament/catalog": { body: overview },
      "GET /api/filament/catalog/filaments": { body: { total: 0, cards: [] } },
    });
    render(standalone);
    const welcome = async () => within(await screen.findByRole("region", { name: start }));
    const card = await welcome();
    expect(screen.getByRole("link", { name: "Add a spool" }).getAttribute("href")).toBe("/filament/spools/new");
    expect(screen.queryByRole("searchbox")).toBeNull();
    await user.click(card.getByRole("link", { name: "Browse catalog" }));
    expect(screen.getByRole("searchbox", { name: "Search the catalog" })).toBeTruthy();
    await user.click(screen.getByRole("link", { name: "My spools" }));
    await user.click((await welcome()).getByRole("link", { name: "Import spools" }));
    expect(screen.getByRole("heading", { name: "Import spools" })).toBeTruthy();
    await user.click(screen.getByRole("link", { name: "← My spools" }));
    await user.click((await welcome()).getByRole("link", { name: "Add a custom spool" }));
    expect(screen.getByRole("heading", { name: "Add a custom spool" })).toBeTruthy();
  });

  test.each(["Guest", "Member"])("a phone shows the empty state for a %s", async (role) => {
    const { happyDOM, innerWidth } = window as unknown as GlobalWindow;
    happyDOM.setViewport({ width: 390 });
    try {
      window.history.replaceState(null, "", "/filament/spools");
      fakeApi({ [SHELF]: { body: empty } });
      if (role === "Guest") {
        guest(standalone);
        await screen.findByText("You have no spools yet.");
        expect(
          screen.getByText("Viewing as a guest. You can look through spools and places, but not change them."),
        ).toBeTruthy();
        expect(screen.queryByRole("heading", { name: start })).toBeNull();
        expect(screen.queryByRole("link", { name: /add|import/i })).toBeNull();
        const page = within(screen.getByRole("main"));
        expect(page.getByRole("link", { name: "Sign in" }).getAttribute("href")).toBe(
          "/login?next=%2Ffilament%2Fspools",
        );
      } else {
        render(standalone);
        await screen.findByRole("heading", { name: start });
        expect(screen.getByRole("link", { name: "+ Add" })).toBeTruthy();
        expect(screen.getByRole("link", { name: "Import spools" }).getAttribute("href")).toBe("/filament/import");
        await userEvent.setup().click(screen.getByRole("link", { name: "Import spools" }));
        expect(await screen.findByText("1 of 4 · File")).toBeTruthy();
        expect(screen.getByRole("link", { name: "My spools" }).getAttribute("href")).toBe("/filament/spools");
      }
    } finally {
      happyDOM.setViewport({ width: innerWidth });
    }
  });

  test("orders without stock still reach the On order list, not first run", async () => {
    window.history.replaceState(null, "", "/filament/spools");
    fakeApi({ ...routes, [SHELF]: { body: { ...empty, counts: { ...empty.counts, on_order: ordered.length } } } });
    render(standalone);
    await userEvent.setup().click(await screen.findByRole("button", { name: "On order · 3" }));
    expect(await screen.findByRole("link", { name: "Ocean Blue" })).toBeTruthy();
    expect(screen.queryByRole("heading", { name: start })).toBeNull();
  });

  test("first run does not replace a bookmark for used up spools", async () => {
    window.history.replaceState(null, "", "/filament/spools?used=true");
    fakeApi({ ...routes, [SHELF]: { body: empty } });
    render(standalone);
    expect(await screen.findByText("No spool is used up yet.")).toBeTruthy();
    expect(screen.queryByRole("heading", { name: start })).toBeNull();
  });

  test("a failed shelf read does not look like an empty installation", async () => {
    window.history.replaceState(null, "", "/filament/spools");
    fakeApi({ [SHELF]: { status: 500 } });
    render(standalone);
    expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("spools_unread");
    expect(screen.queryByRole("heading", { name: start })).toBeNull();
  });
});

describe("used up spools", () => {
  test("Used up lists archived spools newest first, kept in the address", async () => {
    const user = userEvent.setup();
    window.history.replaceState(null, "", "/filament/spools");
    fakeApi({
      [SHELF]: { body: shelf },
      "GET /api/filament/spools/used-up": {
        body: {
          spools: [
            {
              id: "s9",
              code: "J9KDS",
              color: { id: "aqua", name: "Aqua Blue", hex: "5ebddb", hexes: [], transmission_distance: null },
              filament: { id: "p", brand: "Panchroma", name: "Basic PLA", material: "PLA", diameters: [1.75] },
              remaining_grams: 640,
              starting_grams: 1000,
              price: 24.99,
              currency: "USD",
              archived_at: "2026-11-19T10:00:00Z",
              reason: "given_away",
            },
            {
              id: "s2",
              code: "B2RTK",
              color: null,
              filament: null,
              remaining_grams: 0,
              starting_grams: 1000,
              price: null,
              currency: null,
              archived_at: "2026-11-02T10:00:00Z",
              reason: null,
            },
          ],
        },
      },
    });
    render(<FilamentApp />);

    await user.click(await screen.findByRole("button", { name: "Used up · 2" }));

    const usedUp = await screen.findByRole("region", { name: "Used up" });
    expect(window.location.search).toBe("?used=true");
    expect(
      within(usedUp)
        .getAllByRole("listitem")
        .map((item) => item.textContent),
    ).toEqual([
      "Aqua Blue · J9KDSPanchroma Basic PLA · given away Nov 19 · $24.99",
      "Unknown color · B2RTKNot in the catalog · used up Nov 2",
    ]);
    expect(within(usedUp).getByText("Used-up spools are kept with their prints and what you paid.")).toBeTruthy();
    expect(screen.queryByRole("region", { name: "Prusament PETG" })).toBeNull();
    expect(within(usedUp).getByRole("link", { name: "Aqua Blue" }).getAttribute("href")).toBe("/filament/spools/J9KDS");
  });
});
