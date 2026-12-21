import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, render, screen, waitFor, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import { navigate } from "../data/location";
import type { UsedUpSpool } from "../data/spool-changes";
import { card, overview, page, polyterra } from "./fixtures";
import { places } from "./place-fixtures";
import { shelf } from "./spool-fixtures";

const SHELF = "GET /api/filament/spools";
const USED_UP = "GET /api/filament/spools/used-up";
const PLACES = "GET /api/filament/places";
const SEARCH = "GET /api/filament/catalog/filaments";

const usedUp: UsedUpSpool[] = [
  {
    id: "s9",
    code: "J9KDS",
    color: { id: "aqua", name: "Aqua Blue", hex: "5ebddb", hexes: [], transmission_distance: null },
    filament: { id: "p", brand: "Panchroma", name: "Basic PLA", material: "PLA", diameters: [1.75], drying: null },
    remaining_grams: 640,
    starting_grams: 1000,
    price: null,
    currency: null,
    archived_at: "2026-11-19T10:00:00Z",
    reason: null,
    seller: null,
    order_number: null,
  },
];

/** An answer that does not come until the test lets it. */
function held<T>() {
  let give: (reply: { body: T }) => void = () => {};
  const reply = () => new Promise<{ body: T }>((resolve) => (give = resolve));
  return { reply, give: (body: T) => act(async () => give({ body })) };
}

const go = (address: string) => act(async () => navigate(address));

describe("coming back to a page", () => {
  test("Places draws the places it had at once, while they are read again", async () => {
    window.history.replaceState(null, "", "/filament/places");
    const api = fakeApi({
      [PLACES]: { body: places },
      [SHELF]: { body: shelf },
      [USED_UP]: { body: { spools: [] } },
      "GET /api/filament/reusable-spools": { body: { reusable_spools: [] } },
    });
    render(<FilamentApp />);
    await screen.findByRole("region", { name: "Shelf A" });
    await go("/filament/spools");
    await screen.findByRole("region", { name: "Polymaker PolyTerra PLA" });

    const again = held<unknown>();
    api.route(PLACES, again.reply);
    await go("/filament/places");

    expect(screen.getByRole("region", { name: "Shelf A" })).toBeTruthy();
    await again.give(places);
  });

  test("the catalog draws the filaments it found at once, while the search is read again", async () => {
    window.history.replaceState(null, "", "/filament/catalog?q=terra");
    const api = fakeApi({
      "GET /api/filament/catalog": { body: overview },
      [SEARCH]: { body: page([card("pla", "PolyTerra PLA")]) },
      "GET /api/filament/catalog/filaments/pla": { body: polyterra },
      [SHELF]: { body: shelf },
    });
    render(<FilamentApp />);
    await screen.findByRole("link", { name: "PolyTerra PLA" });
    await go("/filament/catalog/pla");
    await screen.findByRole("heading", { level: 1 });

    const again = held<unknown>();
    api.route(SEARCH, again.reply);
    await go("/filament/catalog?q=terra");

    expect(screen.getByRole("link", { name: "PolyTerra PLA" })).toBeTruthy();
    await again.give(page([card("pla", "PolyTerra PLA")]));
  });

  test("Show more waits until the search has been read again", async () => {
    window.history.replaceState(null, "", "/filament/catalog?q=terra");
    const api = fakeApi({
      "GET /api/filament/catalog": { body: overview },
      [SEARCH]: { body: page([card("pla", "PolyTerra PLA")], 2) },
      "GET /api/filament/catalog/filaments/pla": { body: polyterra },
      [SHELF]: { body: shelf },
    });
    render(<FilamentApp />);
    await screen.findByRole("link", { name: "PolyTerra PLA" });
    await go("/filament/catalog/pla");
    await screen.findByRole("heading", { level: 1 });

    // Its pages may have shifted since: a filament you added since can sort before the last one shown.
    const again = held<unknown>();
    api.route(SEARCH, again.reply);
    await go("/filament/catalog?q=terra");

    expect((screen.getByRole("button", { name: "Show more" }) as HTMLButtonElement).disabled).toBe(true);
    await again.give(page([card("pla", "PolyTerra PLA")], 2));
    await waitFor(() =>
      expect((screen.getByRole("button", { name: "Show more" }) as HTMLButtonElement).disabled).toBe(false),
    );
  });
});

describe("when reading a page again fails", () => {
  test("Used up keeps its spools under the error", async () => {
    window.history.replaceState(null, "", "/filament/spools?used=true");
    const api = fakeApi({ [SHELF]: { body: shelf }, [USED_UP]: { body: { spools: usedUp } } });
    render(<FilamentApp />);
    await screen.findByRole("link", { name: "Aqua Blue" });
    await go("/filament/places");

    api.route(USED_UP, { status: 500 });
    api.route(PLACES, { body: places });
    await go("/filament/spools?used=true");

    expect(await screen.findByText("Your spools could not be read. Reload the page to try again.")).toBeTruthy();
    const list = screen.getByRole("region", { name: "Used up" });
    expect(within(list).getByRole("link", { name: "Aqua Blue" })).toBeTruthy();
  });

  test("a filament's page keeps your spools of it under the error", async () => {
    window.history.replaceState(null, "", "/filament/catalog/polymaker-polyterra-pla");
    const api = fakeApi({
      "GET /api/filament/catalog/filaments/polymaker-polyterra-pla": { body: polyterra },
      [SHELF]: { body: shelf },
      [USED_UP]: { body: { spools: [] } },
    });
    render(<FilamentApp />);
    await screen.findByRole("region", { name: "Your spools" });
    await go("/filament/places");

    api.route(SHELF, { status: 500 });
    api.route(PLACES, { body: places });
    await go("/filament/catalog/polymaker-polyterra-pla");

    expect(await screen.findByText("Your spools could not be read. Reload the page to try again.")).toBeTruthy();
    const yours = screen.getByRole("region", { name: "Your spools" });
    expect(within(yours).getByRole("link", { name: "Aqua Blue" })).toBeTruthy();
  });

  test("starting a custom spool from one of yours says the list may be out of date", async () => {
    const user = userEvent.setup();
    window.history.replaceState(null, "", "/filament/spools");
    const api = fakeApi({ [SHELF]: { body: shelf }, [USED_UP]: { body: { spools: [] } } });
    render(<FilamentApp />);
    await screen.findByRole("region", { name: "Polymaker PolyTerra PLA" });

    api.route(SHELF, { status: 500 });
    await go("/filament/spools/new?custom");
    await user.click(await screen.findByRole("radio", { name: /One of your spools/ }));

    const choice = await screen.findByRole("combobox", { name: "Your spool" });
    expect(within(choice).getByRole("option", { name: /Aqua Blue · K7Q2M/ })).toBeTruthy();
    expect((await screen.findByRole("alert")).textContent).toBe(
      "Your spools could not be read. Reload the page to try again.",
    );
  });
});
