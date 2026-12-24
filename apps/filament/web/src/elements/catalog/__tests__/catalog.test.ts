import { expect, test } from "bun:test";
import { mount, open, screen, viewport, waitFor, within } from "../../../__tests__/fixture";
import { card, overview, page, polyterra, threeDFila } from "../../../catalog/__tests__/fixtures";

const OVERVIEW = "GET /api/filament/catalog";
const SEARCH = "GET /api/filament/catalog/filaments";
const DETAIL = "GET /api/filament/catalog/filaments/pla";
const catalog = "/filament/catalog";

const searchbox = () => screen.getByRole<HTMLInputElement>("searchbox", { name: "Search the catalog" });
const more = () => screen.getByRole<HTMLButtonElement>("button", { name: "Show more" });

test("the catalog shows its count and a card per filament", async () => {
  await mount(
    "filament-catalog",
    { [OVERVIEW]: { body: overview }, [SEARCH]: { body: page([card("pla", "PolyTerra PLA", { owned: 3 })], 2285) } },
    { narrow: false },
  );
  const item = within(await screen.findByRole("listitem"));
  expect(item.getByRole("link", { name: "PolyTerra PLA" }).getAttribute("href")).toBe(`${catalog}/pla`);
  expect(item.getAllByRole("definition").map((value) => value.textContent?.trim())).toEqual([
    "190–230°",
    "25–60°",
    "55° · 6 h",
  ]);
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Filament");
  expect(screen.queryByRole("navigation", { name: "Main" })).toBeNull();
});

test("the catalog card draws the display shade and a placeholder for a color without one", async () => {
  await mount("filament-catalog", {
    [OVERVIEW]: { body: overview },
    [SEARCH]: { body: page([card("pla", "Silk PLA", { color_count: 2, swatches: ["#FF8C00", null] })]) },
  });
  const item = await screen.findByRole("listitem");
  const swatches = [...item.querySelectorAll<HTMLElement>(".filament-catalog-swatches .swatch")];
  expect(swatches).toHaveLength(2);
  expect(swatches[0]?.style.background).toBe("#FF8C00");
  expect(swatches[1]?.classList.contains("unknown")).toBe(true);
});

test("searching and filtering keep their choices in the address and ask the service", async () => {
  const expected = "?q=silk&material=PETG&brand=polymaker&color=red&trait=contains_carbon_fiber";
  const { user } = await open(
    catalog,
    {
      [OVERVIEW]: { body: overview },
      [SEARCH]: ({ query }) => {
        const filters = new URLSearchParams(query);
        filters.delete("locale");
        return { body: page(`?${filters}` === expected ? [card("silk", "Red Silk PETG")] : []) };
      },
    },
    { narrow: false },
  );
  const material = within(await screen.findByRole("group", { name: "Material" }));
  await user.type(searchbox(), "silk");
  await user.click(material.getByRole("button", { name: "PETG" }));
  expect(document.activeElement).toBe(material.getByRole("button", { name: "PETG", pressed: true }));
  expect(material.getByRole("button", { name: "Any material" }).getAttribute("aria-pressed")).toBe("false");
  await user.selectOptions(screen.getByRole("combobox", { name: "More brands" }), "polymaker");
  for (const name of ["Red", "Carbon fiber"]) await user.click(screen.getByRole("button", { name }));
  expect((await screen.findByRole("link", { name: "Red Silk PETG" })).getAttribute("href")).toBe(`${catalog}/silk`);
  expect(window.location.search).toBe(expected);
  await user.click(material.getByRole("button", { name: "Any material" }));
  expect(new URLSearchParams(window.location.search).get("material")).toBeNull();
});

test("an old address that asked for only owned filaments shows the whole catalog", async () => {
  await open(`${catalog}?owned=true`, {
    [OVERVIEW]: { body: overview },
    [SEARCH]: ({ query }) => ({
      body: page(new URLSearchParams(query).has("owned") ? [] : [card("pla", "PolyTerra PLA")]),
    }),
  });
  await screen.findByRole("link", { name: "PolyTerra PLA" });
});

test("the six commonest materials are chips and the rest are in a list", async () => {
  await mount(
    "filament-catalog",
    { [OVERVIEW]: { body: overview }, [SEARCH]: { body: page([]) } },
    {
      attributes: { search: "?material=PC" },
      narrow: false,
    },
  );
  const material = within(await screen.findByRole("group", { name: "Material" }));
  expect(material.getAllByRole("button").map((button) => button.textContent)).toEqual([
    "Any material",
    "PLA",
    "PETG",
    "PCTG",
    "ABS",
    "ASA",
    "TPU",
  ]);
  expect(material.getByRole<HTMLSelectElement>("combobox", { name: "More materials" }).value).toBe("PC");
});

test("a row with exactly enough chips for every brand has no More list", async () => {
  await mount(
    "filament-catalog",
    {
      [OVERVIEW]: { body: { ...overview, brand_count: 4, brands: overview.brands.slice(0, 4) } },
      [SEARCH]: { body: page([]) },
    },
    { attributes: { search: "?brand=prusament" }, narrow: false },
  );
  const brands = within(await screen.findByRole("group", { name: "Brand" }));
  expect(brands.getByRole("button", { name: "Prusament" }).getAttribute("aria-pressed")).toBe("true");
  expect(brands.queryByRole("combobox")).toBeNull();
});

test("phone filters carry over to the desktop rows, including choices outside the common chips", async () => {
  const match = "?material=PC&brand=polymaker&trait=contains_carbon_fiber";
  const { user } = await open(
    catalog,
    {
      [OVERVIEW]: { body: overview },
      [SEARCH]: ({ query }) => {
        const filters = new URLSearchParams(query);
        filters.delete("locale");
        return { body: page(`?${filters}` === match ? [card("pc", "Carbon PC")] : []) };
      },
    },
    { narrow: false },
  );
  await screen.findByRole("group", { name: "Material" });
  viewport(true);
  await user.selectOptions(await screen.findByRole("combobox", { name: "Material" }), "PC");
  await user.selectOptions(screen.getByRole("combobox", { name: "Brand" }), "polymaker");
  await user.selectOptions(screen.getByRole("combobox", { name: "Color" }), "red");
  await user.selectOptions(screen.getByRole("combobox", { name: "Trait" }), "contains_carbon_fiber");
  expect(new URLSearchParams(window.location.search).get("color")).toBe("red");
  await user.selectOptions(screen.getByRole("combobox", { name: "Color" }), "");
  await screen.findByRole("link", { name: "Carbon PC" });
  viewport(false);
  expect((await screen.findByRole<HTMLSelectElement>("combobox", { name: "More materials" })).value).toBe("PC");
  expect(screen.getByRole<HTMLSelectElement>("combobox", { name: "More brands" }).value).toBe("polymaker");
  expect(screen.getByRole("button", { name: "Carbon fiber" }).getAttribute("aria-pressed")).toBe("true");
});

const many = (prefix: string) =>
  Array.from({ length: 48 }, (_, index) => card(`${prefix}${index}`, `${prefix} ${index}`));

test("Show more adds the next page after the cards already shown", async () => {
  const { user } = await mount("filament-catalog", {
    [OVERVIEW]: { body: overview },
    [SEARCH]: ({ query }) => ({
      body:
        new URLSearchParams(query).get("offset") === "48"
          ? page([card("last", "The last one")], 49, 48)
          : page(many("Filament"), 49),
    }),
  });
  await user.click(await screen.findByRole("button", { name: "Show more" }));
  await screen.findByRole("link", { name: "The last one" });
  expect(screen.getAllByRole("listitem")).toHaveLength(49);
  expect(screen.queryByRole("button", { name: "Show more" })).toBeNull();
});

test("retrying a failed next page keeps the first page and appends the recovered result", async () => {
  const first = page([card("first", "First filament")], 2);
  const { api, user } = await mount("filament-catalog", {
    [OVERVIEW]: { body: overview },
    [SEARCH]: ({ query }) => (new URLSearchParams(query).has("offset") ? { status: 503 } : { body: first }),
  });
  await user.click(await screen.findByRole("button", { name: "Show more" }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("catalog_unread");
  expect(screen.getByRole("link", { name: "First filament" }).getAttribute("href")).toBe(`${catalog}/first`);
  api.route(SEARCH, ({ query }) => ({
    body: new URLSearchParams(query).has("offset") ? page([card("second", "Second filament")], 2, 1) : first,
  }));
  await user.click(more());
  await screen.findByRole("link", { name: "Second filament" });
  expect(screen.getAllByRole("listitem")).toHaveLength(2);
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a next page still loading for an old search neither holds up nor joins the new one", async () => {
  const pending = Promise.withResolvers<{ body: unknown }>();
  const requested = Promise.withResolvers<void>();
  const { user } = await open(catalog, {
    [OVERVIEW]: { body: overview },
    [SEARCH]: ({ query }) => {
      const params = new URLSearchParams(query);
      if (params.get("offset") === "48") {
        requested.resolve();
        return pending.promise;
      }
      return { body: page(many(params.get("q") === "silk" ? "Silk" : "Any"), 60) };
    },
  });
  await user.click(await screen.findByRole("button", { name: "Show more" }));
  await requested.promise;
  expect(more().disabled).toBe(true);
  await user.type(searchbox(), "silk");
  await screen.findByRole("link", { name: "Silk 0" });
  expect(more().disabled).toBe(false);
  pending.resolve({ body: page([card("stale", "From the old search")], 60, 48) });
  await pending.promise;
  expect(screen.queryByRole("link", { name: "From the old search" })).toBeNull();
  expect(screen.getAllByRole("listitem")).toHaveLength(48);
});

test("an empty standalone Guest search offers no stock changes", async () => {
  await mount(
    "filament-catalog",
    { [OVERVIEW]: { body: overview }, [SEARCH]: { body: page([]) } },
    {
      attributes: { search: "?q=zzz" },
      standalone: true,
      access: { role: "guest" },
    },
  );
  await screen.findByRole("contentinfo");
  expect(screen.queryByRole("link", { name: "Add a custom spool" })).toBeNull();
});

test("with nothing matching it says so, and names its source with links", async () => {
  await mount("filament-catalog", { [OVERVIEW]: { body: overview }, [SEARCH]: { body: page([]) } });
  expect((await screen.findByRole("link", { name: "Add a custom spool" })).getAttribute("href")).toBe(
    "/filament/spools/new?custom",
  );
  const source = within(screen.getByRole("contentinfo"));
  expect(source.getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual([
    "https://openfilamentdatabase.org",
    "https://openfilamentdatabase.org",
  ]);
  expect(screen.queryByRole("listitem")).toBeNull();
});

test("an unreadable catalog says so", async () => {
  await mount("filament-catalog", { [OVERVIEW]: { body: overview }, [SEARCH]: { status: 500 } });
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("catalog_unread");
  expect(screen.queryByRole("listitem")).toBeNull();
});

test("a browser language change refreshes results for the same search", async () => {
  let language = "en-GB";
  const navigator = window.navigator;
  const original = Object.getOwnPropertyDescriptor(navigator, "language");
  Object.defineProperty(navigator, "language", { configurable: true, get: () => language });
  try {
    const fila = card(threeDFila.filament.id, "PLA", { brand: "3D Fila" });
    const { user } = await open(`${catalog}?q=Yellow`, {
      [OVERVIEW]: { body: overview },
      [SEARCH]: ({ query }) => {
        const params = new URLSearchParams(query);
        const term = params.get("q");
        const found = term === "Amarelo" || (term === "Yellow" && params.get("locale") === "en-GB");
        return { body: page(found ? [fila] : []) };
      },
    });
    await screen.findByRole("link", { name: "PLA" });

    language = "pt-BR";
    window.dispatchEvent(new Event("languagechange"));
    await screen.findByRole("link", { name: "Add a custom spool" });
    expect(screen.queryByRole("link", { name: "PLA" })).toBeNull();
    expect(searchbox().value).toBe("Yellow");

    await user.clear(searchbox());
    await user.type(searchbox(), "Amarelo");
    const result = await screen.findByRole("link", { name: "PLA" });
    expect(result.getAttribute("href")).toBe(`${catalog}/${threeDFila.filament.id}`);
  } finally {
    if (original) Object.defineProperty(navigator, "language", original);
    else Reflect.deleteProperty(navigator, "language");
  }
});

test("an ended session goes to sign-in and comes back to the same search", async () => {
  const { api } = await open(`${catalog}?q=pla`, { [OVERVIEW]: { status: 401 }, [SEARCH]: { status: 401 } });
  await waitFor(() => expect(api.navigations().at(-1)).toBe("/login?next=%2Ffilament%2Fcatalog%3Fq%3Dpla"));
  expect(screen.queryByRole("alert")).toBeNull();
});

test("← Catalog on a filament and the Catalog section return to what was shown", async () => {
  const { user } = await open(`${catalog}?q=terra&material=PLA`, {
    [OVERVIEW]: { body: overview },
    [SEARCH]: { body: page([card("pla", "PolyTerra PLA")]) },
    [DETAIL]: { body: polyterra },
  });
  await user.click(await screen.findByRole("link", { name: "PolyTerra PLA" }));
  await screen.findByRole("heading", { name: "PolyTerra PLA", level: 1 });
  await user.click(screen.getByRole("link", { name: "← Catalog" }));
  expect((await screen.findByRole<HTMLInputElement>("searchbox")).value).toBe("terra");
  expect(window.location.search).toBe("?q=terra&material=PLA");
  await user.click(screen.getByRole("link", { name: "My spools" }));
  await user.click(await screen.findByRole("link", { name: "Catalog" }));
  expect(window.location.search).toBe("?q=terra&material=PLA");
});
