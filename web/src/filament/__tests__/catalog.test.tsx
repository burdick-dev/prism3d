import { describe, expect, test } from "bun:test";
import { render as guest } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { GlobalWindow } from "happy-dom";
import { act, render, screen, waitFor, within } from "../../__tests__/as-member";
import { fakeApi, type Sent } from "../../__tests__/fake-api";
import { FilamentScreen } from "../../lit-slice/filament-route";
import { FilamentApp } from "../app";
import { FilamentHost, selfHosted } from "../host";
import { card, overview, page } from "./fixtures";

const SEARCH = "GET /api/filament/catalog/filaments";

function open(path: string, search: (sent: Sent) => { body: unknown } = () => ({ body: page([]) })) {
  window.history.replaceState(null, "", path);
  const api = fakeApi({ "GET /api/filament/catalog": { body: overview }, [SEARCH]: search });
  render(<FilamentApp />);
  return api;
}

const lastQuery = (api: ReturnType<typeof fakeApi>) => api.sent("GET", "/api/filament/catalog/filaments").at(-1)?.query;

describe("the filament catalog", () => {
  test("the catalog shows its count and a card per filament", async () => {
    open("/filament/catalog", () => ({ body: page([card("pla", "PolyTerra PLA", { owned: 3 })], 2285) }));

    expect(await screen.findByText("2,285 filaments")).toBeTruthy();
    expect(screen.getByRole("heading", { level: 1, name: "Filament" })).toBeTruthy();
    expect(
      await screen.findByText("Every filament in the Open Filament Database: 2,285 from 186 brands."),
    ).toBeTruthy();
    const item = screen.getByRole("listitem");
    expect(within(item).getByRole("link", { name: "PolyTerra PLA" }).getAttribute("href")).toBe(
      "/filament/catalog/pla",
    );
    expect(within(item).getByText("PLA · 1.75 mm · 28 colors")).toBeTruthy();
    expect(within(item).getByText("190–230°")).toBeTruthy();
    expect(within(item).getByText("55° · 6 h")).toBeTruthy();
    expect(within(item).getByText("+20")).toBeTruthy();
    expect(within(item).getByText("You own 3 spools")).toBeTruthy();
    expect(screen.queryByRole("navigation", { name: "Main" })).toBeNull();
  });

  test("searching and filtering keep their choices in the address and ask the service", async () => {
    const user = userEvent.setup();
    const api = open("/filament/catalog");
    const material = await screen.findByRole("group", { name: "Material" });

    await user.type(screen.getByRole("searchbox", { name: "Search the catalog" }), "silk");
    expect(lastQuery(api)).toBe("?q=silk");

    await user.click(within(material).getByRole("button", { name: "PETG" }));
    // A filter is the same page, so focus stays on the filter.
    expect(document.activeElement).toBe(within(material).getByRole("button", { name: "PETG" }));
    expect(within(material).getByRole("button", { name: "PETG" }).getAttribute("aria-pressed")).toBe("true");
    expect(within(material).getByRole("button", { name: "Any material" }).getAttribute("aria-pressed")).toBe("false");
    await user.selectOptions(screen.getByRole("combobox", { name: "More brands" }), "polymaker");
    await user.click(screen.getByRole("button", { name: "Red" }));
    await user.click(screen.getByRole("button", { name: "Carbon fiber" }));
    await user.click(screen.getByRole("button", { name: "Only what I own" }));

    const expected = "?q=silk&material=PETG&brand=polymaker&color=red&trait=contains_carbon_fiber&owned=true";
    expect(window.location.search).toBe(expected);
    expect(lastQuery(api)).toBe(expected);

    await user.click(within(material).getByRole("button", { name: "Any material" }));
    expect(new URLSearchParams(window.location.search).has("material")).toBe(false);
  });

  test("the six commonest materials are chips and the rest are in a list", async () => {
    open("/filament/catalog?material=PC");
    const material = await screen.findByRole("group", { name: "Material" });
    const chips = within(material)
      .getAllByRole("button")
      .map((button) => button.textContent);
    expect(chips).toEqual(["Any material", "PLA", "PETG", "PCTG", "ABS", "ASA", "TPU"]);
    const more = within(material).getByRole("combobox", { name: "More materials" }) as HTMLSelectElement;
    expect(more.value).toBe("PC");
  });
});

describe("catalog filter layouts", () => {
  test("a row with exactly enough chips for every brand has no More list", async () => {
    window.history.replaceState(null, "", "/filament/catalog?brand=prusament");
    fakeApi({
      "GET /api/filament/catalog": { body: { ...overview, brand_count: 4, brands: overview.brands.slice(0, 4) } },
      [SEARCH]: { body: page([]) },
    });
    render(<FilamentApp />);
    const brands = within(await screen.findByRole("group", { name: "Brand" }));
    expect(brands.getByRole("button", { name: "Prusament", pressed: true })).toBeTruthy();
    expect(brands.queryByRole("combobox")).toBeNull();
  });

  test("phone filters carry over to the desktop rows, including choices outside the common chips", async () => {
    const user = userEvent.setup();
    const { happyDOM, innerWidth } = window as unknown as GlobalWindow;
    const match = "?material=PC&brand=polymaker&trait=contains_carbon_fiber";
    open("/filament/catalog", ({ query }) => ({
      body: page(query === match ? [card("pc", "Carbon PC", { material: "PC" })] : []),
    }));
    await screen.findByRole("group", { name: "Material" });
    try {
      act(() => happyDOM.setViewport({ width: 390 }));
      const material = screen.getByRole("combobox", { name: "Material" });
      const brand = screen.getByRole("combobox", { name: "Brand" });
      const color = screen.getByRole("combobox", { name: "Color" });
      const trait = screen.getByRole("combobox", { name: "Trait" });
      await user.selectOptions(material, "PC");
      await user.selectOptions(brand, "Polymaker");
      await user.selectOptions(color, "Red");
      await user.selectOptions(trait, "Carbon fiber");
      expect(window.location.search).toBe("?material=PC&brand=polymaker&color=red&trait=contains_carbon_fiber");
      expect(screen.getByText("No filament matches. Try fewer filters.")).toBeTruthy();

      await user.selectOptions(color, "");
      expect(await screen.findByRole("link", { name: "Carbon PC" })).toBeTruthy();
      expect(window.location.search).toBe(match);
      act(() => happyDOM.setViewport({ width: 1280 }));
      expect(screen.getByRole("combobox", { name: "More materials" })).toHaveProperty("value", "PC");
      expect(screen.getByRole("combobox", { name: "More brands" })).toHaveProperty("value", "polymaker");
      expect(screen.getByRole("button", { name: "Carbon fiber", pressed: true })).toBeTruthy();
    } finally {
      act(() => happyDOM.setViewport({ width: innerWidth }));
    }
  });
});

describe("paging through the catalog", () => {
  test("Show more adds the next page after the cards already shown", async () => {
    const user = userEvent.setup();
    const first = Array.from({ length: 48 }, (_, index) => card(`f${index}`, `Filament ${index}`));
    const api = open("/filament/catalog", (sent) =>
      sent.query.includes("offset=48")
        ? { body: page([card("last", "The last one")], 49, 48) }
        : { body: page(first, 49) },
    );

    await user.click(await screen.findByRole("button", { name: "Show more" }));

    expect(await screen.findByRole("link", { name: "The last one" })).toBeTruthy();
    expect(screen.getAllByRole("listitem")).toHaveLength(49);
    expect(lastQuery(api)).toBe("?offset=48");
    expect(screen.queryByRole("button", { name: "Show more" })).toBeNull();
  });

  test("a next page still loading for an old search neither holds up nor joins the new one", async () => {
    const user = userEvent.setup();
    const many = (prefix: string) =>
      Array.from({ length: 48 }, (_, index) => card(`${prefix}${index}`, `${prefix} ${index}`));
    let finishOld: (reply: { body: unknown }) => void = () => {};
    window.history.replaceState(null, "", "/filament/catalog");
    fakeApi({
      "GET /api/filament/catalog": { body: overview },
      [SEARCH]: (sent) => {
        if (sent.query === "?offset=48") return new Promise((resolve) => (finishOld = resolve));
        if (sent.query.startsWith("?q=silk")) return { body: page(many("Silk"), 60) };
        return { body: page(many("Any"), 60) };
      },
    });
    render(<FilamentApp />);
    await user.click(await screen.findByRole("button", { name: "Show more" }));
    expect((screen.getByRole("button", { name: "Show more" }) as HTMLButtonElement).disabled).toBe(true);

    await user.type(screen.getByRole("searchbox", { name: "Search the catalog" }), "silk");
    expect(await screen.findByRole("link", { name: "Silk 0" })).toBeTruthy();
    expect((screen.getByRole("button", { name: "Show more" }) as HTMLButtonElement).disabled).toBe(false);

    await act(async () => finishOld({ body: page([card("stale", "From the old search")], 60, 48) }));
    expect(screen.queryByRole("link", { name: "From the old search" })).toBeNull();
    expect(screen.getAllByRole("listitem")).toHaveLength(48);
  });
});

describe("when the catalog has nothing to show", () => {
  test("an empty standalone Guest search offers no stock changes", async () => {
    window.history.replaceState(null, "", "/filament/catalog?q=zzz");
    fakeApi({ "GET /api/filament/catalog": { body: overview }, [SEARCH]: { body: page([], 0) } });
    guest(
      <FilamentHost value={selfHosted}>
        <FilamentScreen />
      </FilamentHost>,
    );
    await screen.findByText("No filament matches. Try fewer filters.");
    expect(screen.queryByRole("link", { name: "Add a custom spool" })).toBeNull();
    expect(screen.getByRole("link", { name: "Sign in" }).getAttribute("href")).toBe(
      `/login?next=${encodeURIComponent("/filament/catalog?q=zzz")}`,
    );
  });

  test("with nothing matching it says so, and names its source with links", async () => {
    open("/filament/catalog?q=zzz", () => ({ body: page([], 0) }));

    expect(await screen.findByText("No filament matches. Try fewer filters.")).toBeTruthy();
    expect(screen.getByRole("link", { name: "Add a custom spool" }).getAttribute("href")).toBe(
      "/filament/spools/new?custom",
    );
    const source = screen.getByRole("contentinfo");
    expect(
      within(source)
        .getAllByRole("link")
        .map((link) => link.getAttribute("href")),
    ).toEqual(["https://openfilamentdatabase.org", "https://openfilamentdatabase.org"]);
  });

  test("an unreadable catalog says so", async () => {
    window.history.replaceState(null, "", "/filament/catalog");
    fakeApi({ "GET /api/filament/catalog": { body: overview }, [SEARCH]: { status: 500 } });
    render(<FilamentApp />);

    expect((await screen.findByRole("alert")).textContent).toBe(
      "The filament catalog could not be read. Reload the page to try again.",
    );
    expect(screen.queryByText("Looking…")).toBeNull();
  });

  test("an ended session goes to sign-in and comes back to the same search", async () => {
    window.history.replaceState(null, "", "/filament/catalog?q=pla");
    const api = fakeApi({ "GET /api/filament/catalog": { status: 401 }, [SEARCH]: { status: 401 } });
    render(<FilamentApp />);

    await waitFor(() => expect(api.navigations().at(-1)).toBe("/login?next=%2Ffilament%2Fcatalog%3Fq%3Dpla"));
    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("the catalog remembers its search and filters", () => {
  test("← Catalog on a filament and the Catalog section return to what was shown", async () => {
    const user = userEvent.setup();
    open("/filament/catalog?q=terra&material=PLA", () => ({ body: page([card("pla", "PolyTerra PLA")]) }));

    await user.click(await screen.findByRole("link", { name: "PolyTerra PLA" }));
    await user.click(await screen.findByRole("link", { name: "← Catalog" }));
    expect(window.location.search).toBe("?q=terra&material=PLA");
    expect((screen.getByRole("searchbox", { name: "Search the catalog" }) as HTMLInputElement).value).toBe("terra");

    await user.click(screen.getByRole("link", { name: "My spools" }));
    await user.click(await screen.findByRole("link", { name: "Catalog" }));
    expect(window.location.search).toBe("?q=terra&material=PLA");
  });
});
