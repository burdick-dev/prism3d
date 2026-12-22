import { afterEach, describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, render, screen, waitFor, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { Group, PlaceKind, Shelf, SpoolPlace } from "../data/spools";
import { listed } from "./spool-fixtures";

const filament = (brand: string, name: string, material = "PLA") => ({
  id: `${brand} ${name}`.toLowerCase().replaceAll(" ", "-"),
  brand,
  name,
  material,
  diameters: [1.75],
  drying: null,
});

const place = (kind: PlaceKind, name: string, code: string): SpoolPlace => ({
  code,
  name,
  kind,
  path: name,
  column: null,
  row: null,
  position: null,
});

// Polymaker has three spools; Anycubic, Bambu Lab, Elegoo, Prusament and Sunlu two; eSun and Overture
// one. Overture is a custom spool's own brand; the last spool has no filament, so no brand. Sunlu
// comes first, so the order of the brands is not the order of the list.
const groups: Group[] = [
  {
    filament: filament("Sunlu", "PLA"),
    spools: [listed("K7Q2M", "Yellow", { seller: "Amazon" }), listed("C4ZNQ", "Ivory")],
  },
  {
    filament: filament("Anycubic", "PLA"),
    spools: [listed("C3MWP", "Grey", { place: place("dryer", "Sunlu S4", "D42") }), listed("P5TGH", "Cobalt")],
  },
  {
    filament: filament("Bambu Lab", "PLA Basic"),
    spools: [
      listed("A2XKN", "Jade White", { place: place("ams", "H2C AMS A", "A42"), seller: "Amazon" }),
      listed("B2RTK", "Cyan", { place: place("external", "H2C external", "E42") }),
    ],
  },
  { filament: filament("Elegoo", "Rapid PETG", "PETG"), spools: [listed("D4GKR", "Red"), listed("G6YHT", "Lime")] },
  { filament: filament("eSun", "PLA+"), spools: [listed("E5NHT", "Pine Green")] },
  { filament: { ...filament("Overture", "Matte PLA"), id: "" }, spools: [listed("F6WQB", "Rock")] },
  {
    filament: filament("Polymaker", "PolyTerra PLA"),
    spools: [
      listed("G7QXA", "Aqua Blue", { place: place("shelf", "Shelf A", "S42") }),
      listed("H8VPM", "Black", { remaining_grams: 210, running_low: true }),
      listed("J9KDS", "Sakura Pink", { order_number: "112-4471" }),
    ],
  },
  {
    filament: filament("Prusament", "PETG", "PETG"),
    spools: [listed("A7MRC", "Orange"), listed("K2BWN", "Galaxy Black")],
  },
  { filament: null, spools: [listed("B3XR9", "Lost")] },
];

const shelf: Shelf = {
  attribution: null,
  counts: { spools: 16, in_printers: 2, drying: 1, running_low: 1, used_up: 0, on_order: 0 },
  groups,
};

function open(path: string, body: Shelf = shelf) {
  window.history.replaceState(null, "", path);
  fakeApi({ "GET /api/filament/spools": { body } });
  render(<FilamentApp />);
}

/** The spools listed, by color. */
const shown = () => screen.queryAllByRole("listitem").map((row) => within(row).getByRole("link").textContent);
const pressed = (name: string) => screen.getByRole("button", { name }).getAttribute("aria-pressed");
const chips = (row: string) =>
  within(screen.getByRole("group", { name: row }))
    .getAllByRole("button")
    .map((chip) => chip.textContent);

const realMatchMedia = window.matchMedia;
afterEach(() => {
  window.matchMedia = realMatchMedia;
});

describe("My spools' count tiles", () => {
  test("In printers shows the spools in an AMS or on an external holder; choosing it again shows every spool", async () => {
    const user = userEvent.setup();
    open("/filament/spools");

    await user.click(await screen.findByRole("button", { name: "In printers 2" }));

    expect(shown()).toEqual(["Jade White", "Cyan"]);
    expect(window.location.search).toBe("?in=printers");
    expect(pressed("In printers 2")).toBe("true");
    expect(pressed("Spools 16")).toBe("false");
    expect(pressed("Spools · 16")).toBe("false");

    await user.click(screen.getByRole("button", { name: "In printers 2" }));

    expect(shown()).toHaveLength(16);
    expect(window.location.search).toBe("");
    expect(pressed("Spools 16")).toBe("true");
    expect(pressed("Spools · 16")).toBe("true");
  });

  test("old Drying links show In dryers, and a Show chip clears it", async () => {
    const user = userEvent.setup();
    open("/filament/spools?in=drying");

    expect(await screen.findByRole("link", { name: "Grey" })).toBeTruthy();
    expect(shown()).toEqual(["Grey"]);
    expect(pressed("In dryers 1")).toBe("true");

    await user.click(screen.getByRole("button", { name: "Running low · 1" }));

    expect(shown()).toEqual(["Black"]);
    expect(window.location.search).toBe("?low=true");
    expect(pressed("In dryers 1")).toBe("false");
    expect(pressed("Running low 1")).toBe("true");
  });

  test("Running low shows what the Running low chip shows, and Spools shows every spool again", async () => {
    const user = userEvent.setup();
    open("/filament/spools?in=printers");

    await user.click(await screen.findByRole("button", { name: "Running low 1" }));

    expect(shown()).toEqual(["Black"]);
    expect(window.location.search).toBe("?low=true");
    expect(pressed("Running low · 1")).toBe("true");
    expect(pressed("In printers 2")).toBe("false");

    await user.click(screen.getByRole("button", { name: "Spools 16" }));

    expect(shown()).toHaveLength(16);
    expect(window.location.search).toBe("");
  });

  test("Back returns to the tile chosen before", async () => {
    const user = userEvent.setup();
    open("/filament/spools");

    await user.click(await screen.findByRole("button", { name: "In printers 2" }));
    await user.click(screen.getByRole("button", { name: "In dryers 1" }));
    expect(shown()).toEqual(["Grey"]);

    await act(async () => window.history.back());

    await waitFor(() => expect(shown()).toEqual(["Jade White", "Cyan"]));
    expect(pressed("In printers 2")).toBe("true");
  });

  test("on a phone the tiles filter too, and the first chip reads Spools", async () => {
    window.matchMedia = ((query: string) => ({
      matches: true,
      media: query,
      addEventListener() {},
      removeEventListener() {},
    })) as unknown as typeof window.matchMedia;
    const user = userEvent.setup();
    open("/filament/spools");

    await user.click(await screen.findByRole("button", { name: "In dryers 1" }));

    expect(shown()).toEqual(["Grey"]);
    // In printers and In dryers are left to the tiles on a phone.
    expect(chips("Show")).toEqual(["Spools 16", "Low 1"]);
    expect(screen.queryByRole("group", { name: "Brand" })).toBeNull();
    await user.selectOptions(screen.getByRole("combobox", { name: "Place" }), "Shelf A");
    expect(shown()).toEqual(["Aqua Blue"]);
  });
});

// ELEGOO in the catalog and Elegoo on a custom spool, one spool each.
const elegoo: Shelf = {
  attribution: null,
  counts: { spools: 3, in_printers: 0, drying: 0, running_low: 0, used_up: 0, on_order: 0 },
  groups: [
    { filament: filament("Anycubic", "PLA"), spools: [listed("C3MWP", "Grey")] },
    { filament: filament("ELEGOO", "Rapid PETG", "PETG"), spools: [listed("D4GKR", "Red")] },
    { filament: { ...filament("Elegoo ", "PLA"), id: "" }, spools: [listed("G6YHT", "Lime")] },
  ],
};

describe("My spools' brands", () => {
  test("the five brands with the most spools, ties by name, and the rest under More brands", async () => {
    const user = userEvent.setup();
    open("/filament/spools");

    expect(await screen.findByRole("group", { name: "Brand" })).toBeTruthy();
    expect(chips("Brand")).toEqual([
      "All brands",
      "Polymaker",
      "Anycubic",
      "Bambu Lab",
      "Elegoo",
      "Prusament",
      "More brands ▾",
    ]);

    await user.click(screen.getByRole("button", { name: "More brands ▾" }));

    expect(screen.getAllByRole("menuitem").map((item) => item.textContent)).toEqual(["eSun", "Overture", "Sunlu"]);
  });

  test("a brand and a material narrow the list together, kept in the address", async () => {
    const user = userEvent.setup();
    open("/filament/spools");

    await user.click(await screen.findByRole("button", { name: "Bambu Lab" }));

    expect(shown()).toEqual(["Jade White", "Cyan"]);
    expect(window.location.search).toBe("?brand=Bambu+Lab");
    expect(pressed("Bambu Lab")).toBe("true");
    expect(pressed("All brands")).toBe("false");

    await user.click(screen.getByRole("button", { name: "Prusament" }));
    await user.click(screen.getByRole("button", { name: "PLA" }));

    expect(shown()).toEqual([]);
    expect(screen.getByText("No spool matches. Try another search.")).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "PETG" }));

    expect(shown()).toEqual(["Orange", "Galaxy Black"]);
    expect(window.location.search).toBe("?material=PETG&brand=Prusament");
  });

  test("a brand from More brands shows on its chip while chosen", async () => {
    const user = userEvent.setup();
    open("/filament/spools");

    await user.click(await screen.findByRole("button", { name: "More brands ▾" }));
    await user.click(screen.getByRole("menuitem", { name: "Overture" }));

    expect(shown()).toEqual(["Rock"]);
    expect(window.location.search).toBe("?brand=Overture");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(screen.getByRole("button", { name: "Overture ▾" })).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "All brands" }));

    expect(shown()).toHaveLength(16);
    expect(screen.getByRole("button", { name: "More brands ▾" })).toBeTruthy();
  });

  test("brands that differ only by letter case are one brand, by the catalog's spelling on a tie", async () => {
    const user = userEvent.setup();
    open("/filament/spools", elegoo);

    expect(await screen.findByRole("group", { name: "Brand" })).toBeTruthy();
    expect(chips("Brand")).toEqual(["All brands", "ELEGOO", "Anycubic"]);

    await user.click(screen.getByRole("button", { name: "ELEGOO" }));

    expect(shown()).toEqual(["Red", "Lime"]);
    expect(window.location.search).toBe("?brand=ELEGOO");
  });

  test("the brand in the address matches ignoring letter case", async () => {
    open("/filament/spools?brand=elegoo", elegoo);

    expect(await screen.findByRole("link", { name: "Red" })).toBeTruthy();
    expect(shown()).toEqual(["Red", "Lime"]);
    expect(pressed("ELEGOO")).toBe("true");
  });
});

describe("My spools' chips, staying usable", () => {
  test("closing More brands by keyboard puts focus back on its chip", async () => {
    const user = userEvent.setup();
    open("/filament/spools");

    await user.click(await screen.findByRole("button", { name: "More brands ▾" }));
    await user.tab();
    await user.keyboard("{Escape}");

    expect(screen.queryByRole("menu")).toBeNull();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "More brands ▾" }));

    await user.click(screen.getByRole("button", { name: "More brands ▾" }));
    await user.tab();
    await user.keyboard("{Enter}");

    expect(window.location.search).toBe("?brand=eSun");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "eSun ▾" }));
  });

  test("a chosen brand no spool has leaves All brands to go back by", async () => {
    const user = userEvent.setup();
    const oneBrand: Shelf = { ...shelf, groups: groups.slice(0, 1) };
    open("/filament/spools?brand=Overture", oneBrand);

    expect(await screen.findByText("No spool matches. Try another search.")).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "All brands" }));

    expect(shown()).toEqual(["Yellow", "Ivory"]);
    expect(window.location.search).toBe("");
  });

  test("Used up keeps the material and brand chips, and they narrow it", async () => {
    const user = userEvent.setup();
    window.history.replaceState(null, "", "/filament/spools?used=true");
    fakeApi({
      "GET /api/filament/spools": { body: shelf },
      "GET /api/filament/spools/used-up": { body: { spools: usedUp } },
    });
    render(<FilamentApp />);
    const region = await screen.findByRole("region", { name: "Used up" });

    await user.click(within(screen.getByRole("group", { name: "Brand" })).getByRole("button", { name: "Bambu Lab" }));

    expect(
      within(region)
        .getAllByRole("link")
        .map((link) => link.textContent),
    ).toEqual(["Old Green"]);
  });
});

describe("My spools' search", () => {
  test("finds spools by where they were purchased from and by purchase order number", async () => {
    const user = userEvent.setup();
    open("/filament/spools");
    const search = await screen.findByRole("searchbox", { name: "Find a spool" });

    await user.type(search, "amazon");

    expect(shown()).toEqual(["Yellow", "Jade White"]);

    await user.clear(search);
    await user.type(search, "112-4471");

    expect(shown()).toEqual(["Sakura Pink"]);
  });

  test("finds spools by filament and by code in lower case, and no longer by a number", async () => {
    const user = userEvent.setup();
    open("/filament/spools");
    const search = await screen.findByRole("searchbox", { name: "Find a spool" });

    await user.type(search, "rapid petg");
    expect(shown()).toEqual(["Red", "Lime"]);

    await user.clear(search);
    await user.type(search, "j9kds");
    expect(shown()).toEqual(["Sakura Pink"]);

    await user.clear(search);
    await user.type(search, "#9");
    expect(screen.getByText("No spool matches. Try another search.")).toBeTruthy();
  });

  test("says what it searches by in an ⓘ tip, shown on focus and hidden by Escape", async () => {
    const user = userEvent.setup();
    open("/filament/spools");
    const search = await screen.findByRole("searchbox", { name: "Find a spool" });
    const words = "Search by color, brand, filament, place, code, store or purchase order number.";

    expect(search.getAttribute("placeholder")).toBe("Find a spool");
    expect(screen.queryByRole("tooltip")).toBeNull();
    await user.click(search);
    await user.tab();
    const info = screen.getByRole("button", { name: "What you can search by" });
    expect(document.activeElement).toBe(info);
    const tip = screen.getByRole("tooltip");
    expect(tip.textContent).toBe(words);
    expect(search.getAttribute("aria-describedby")).toBe(tip.id);
    expect(info.getAttribute("aria-describedby")).toBe(tip.id);

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("tooltip")).toBeNull();
    expect(document.activeElement).toBe(info);
  });

  test("on a touch screen a tap opens the search tip and a second tap closes it", async () => {
    const user = userEvent.setup();
    open("/filament/spools");
    const info = await screen.findByRole("button", { name: "What you can search by" });

    await user.pointer({ keys: "[TouchA]", target: info });
    expect(screen.getByRole("tooltip")).toBeTruthy();

    await user.pointer({ keys: "[TouchA]", target: info });
    expect(screen.queryByRole("tooltip")).toBeNull();
  });
});

// Two used-up spools: a Bambu Lab one and a Polymaker one.
const gone = (code: string, color: string, brand: string, name: string) => ({
  id: code,
  code,
  color: { id: color.toLowerCase(), name: color, hex: "#777777", hexes: [], transmission_distance: null },
  filament: filament(brand, name),
  remaining_grams: 0,
  starting_grams: 1000,
  price: null,
  currency: null,
  archived_at: "2026-11-28T10:00:00Z",
  reason: null,
  seller: null,
  order_number: null,
});
const usedUp = [
  gone("W7XQA", "Old Green", "Bambu Lab", "PLA Basic"),
  gone("Z8KRT", "Old Rose", "Polymaker", "PolyTerra PLA"),
];

function openWithUsedUp(path: string) {
  window.history.replaceState(null, "", path);
  fakeApi({
    "GET /api/filament/spools": { body: shelf },
    "GET /api/filament/spools/used-up": { body: { spools: usedUp } },
  });
  render(<FilamentApp />);
}

describe("My spools' Show row", () => {
  test("counts only what the search, material and brand let through, and leaves out a choice with none", async () => {
    openWithUsedUp("/filament/spools?brand=Bambu+Lab");

    await screen.findByRole("link", { name: "Jade White" });
    await waitFor(() => expect(chips("Show")).toEqual(["Spools · 2", "In printers · 2", "Used up · 1"]));
    // The tiles still count every spool you have, so none is chosen while the brand narrows the list.
    expect(pressed("Spools 16")).toBe("false");
    expect(pressed("Spools · 2")).toBe("true");
  });

  test("a search unchooses the tiles, and clearing it chooses the tile again", async () => {
    const user = userEvent.setup();
    openWithUsedUp("/filament/spools?in=drying");

    const search = await screen.findByRole("searchbox", { name: "Find a spool" });
    expect(pressed("In dryers 1")).toBe("true");
    await user.type(search, "grey");
    expect(pressed("In dryers 1")).toBe("false");
    expect(pressed("In dryers · 1")).toBe("true");
    await user.clear(search);
    expect(pressed("In dryers 1")).toBe("true");
  });

  test("a search only used-up spools match shows only Used up", async () => {
    const user = userEvent.setup();
    openWithUsedUp("/filament/spools");

    await user.type(await screen.findByRole("searchbox", { name: "Find a spool" }), "old rose");

    await waitFor(() => expect(chips("Show")).toEqual(["Used up · 1"]));
  });

  test("a material alone unchooses the tiles too", async () => {
    openWithUsedUp("/filament/spools?material=PLA");

    await screen.findByRole("link", { name: "Jade White" });
    expect(pressed("Spools 16")).toBe("false");
  });

  test("an empty brand or material in the address narrows nothing, so the tile stays chosen", async () => {
    openWithUsedUp("/filament/spools?brand=&material=");

    await screen.findByRole("link", { name: "Jade White" });
    expect(pressed("Spools 16")).toBe("true");
  });

  test("a tile starts over: it clears search, material, brand and place before its own filter", async () => {
    const user = userEvent.setup();
    openWithUsedUp("/filament/spools?q=jade&material=PLA&brand=Bambu+Lab&place=A42");

    await user.click(await screen.findByRole("button", { name: "In dryers 1" }));

    expect(window.location.search).toBe("?in=dryers");
    expect(shown()).toEqual(["Grey"]);
  });
});

describe("My spools by place", () => {
  test("each place appears once across groups and spots, with the place code kept in the address", async () => {
    const user = userEvent.setup();
    const cabinet = place("cabinet", "Dry box", "B42");
    open("/filament/spools", {
      ...shelf,
      groups: [
        ...groups,
        { filament: filament("A", "PLA"), spools: [listed("P3X7K", "Coral", { place: cabinet })] },
        {
          filament: filament("B", "PLA"),
          spools: [listed("X7KV2", "Peach", { place: { ...cabinet, row: 2, path: "Dry box, row 2" } })],
        },
      ],
      counts: { ...shelf.counts, spools: 18 },
    });
    const picker = await screen.findByRole("combobox", { name: "Place" });
    expect(
      within(picker)
        .getAllByRole("option")
        .map((option) => option.textContent),
    ).toEqual(["All places", "Holding", "Dry box", "H2C AMS A", "H2C external", "Shelf A", "Sunlu S4"]);
    await user.selectOptions(picker, "Dry box");
    expect(window.location.search).toBe("?place=B42");
    expect(shown()).toEqual(["Coral", "Peach"]);
    expect(pressed("Spools 18")).toBe("false");
    expect(chips("Show")).toEqual(["Spools · 2"]);
    await user.selectOptions(picker, "All places");
    expect(shown()).toHaveLength(18);
    expect(window.location.search).toBe("");
  });

  test("Holding means unplaced and combines with search, brand, material and low stock", async () => {
    const user = userEvent.setup();
    open("/filament/spools?q=poly&material=PLA&brand=Polymaker");
    const picker = await screen.findByRole("combobox", { name: "Place" });
    await user.selectOptions(picker, "Holding");
    expect(shown()).toEqual(["Black", "Sakura Pink"]);
    expect(chips("Show")).toEqual(["Spools · 2", "Running low · 1"]);
    await user.click(screen.getByRole("button", { name: "Running low · 1" }));
    expect(shown()).toEqual(["Black"]);
    expect(window.location.search).toBe("?q=poly&material=PLA&brand=Polymaker&place=holding&low=true");
    await user.selectOptions(picker, "All places");
    expect(window.location.search).toBe("?q=poly&material=PLA&brand=Polymaker&low=true");
  });

  test("places with the same name, even Holding, can be picked separately", async () => {
    const user = userEvent.setup();
    open("/filament/spools", {
      ...shelf,
      groups: [
        {
          filament: filament("A", "PLA"),
          spools: [
            listed("P3X7K", "Coral", { place: place("dryer", "Dry box", "D42") }),
            listed("X7KV2", "Peach", { place: place("dryer", "Dry box", "D43") }),
            listed("K7Q2M", "Yellow", { place: place("shelf", "Holding", "S42") }),
            listed("C4ZNQ", "Ivory"),
          ],
        },
      ],
      counts: { ...shelf.counts, spools: 4, drying: 2, in_printers: 0, running_low: 0 },
    });
    await user.click(await screen.findByRole("button", { name: "In dryers 2" }));
    expect(shown()).toEqual(["Coral", "Peach"]);
    const picker = screen.getByRole("combobox", { name: "Place" });
    await user.selectOptions(picker, "Dry box · D43");
    expect(shown()).toEqual(["Peach"]);
    expect(chips("Show")).toEqual(["Spools · 1", "In dryers · 1"]);
    await user.selectOptions(picker, "Holding");
    expect(shown()).toEqual(["Ivory"]);
    await user.selectOptions(picker, "Holding · S42");
    expect(shown()).toEqual(["Yellow"]);
  });
});

describe("My spools’ place filter when other filters change", () => {
  test("a place narrows a matching Show filter and replaces an incompatible one", async () => {
    const user = userEvent.setup();
    open("/filament/spools?material=PLA");
    await user.click(await screen.findByRole("button", { name: "In dryers · 1" }));
    expect(shown()).toEqual(["Grey"]);
    const picker = screen.getByRole("combobox", { name: "Place" });
    await user.selectOptions(picker, "Sunlu S4");
    expect(window.location.search).toBe("?material=PLA&in=dryers&place=D42");
    expect(pressed("In dryers · 1")).toBe("true");
    await user.selectOptions(picker, "H2C external");
    expect(shown()).toEqual(["Cyan"]);
    expect(window.location.search).toBe("?material=PLA&place=E42");
    await act(async () => window.history.back());
    await waitFor(() => expect(shown()).toEqual(["Grey"]));
    expect(within(picker).getByRole("option", { selected: true }).textContent).toBe("Sunlu S4");
  });

  test("Used up drops the place rather than treating archived spools as Holding", async () => {
    const user = userEvent.setup();
    openWithUsedUp("/filament/spools?place=holding");
    expect(await screen.findByRole("button", { name: "Spools · 12" })).toBeTruthy();
    await user.click(await screen.findByRole("button", { name: "Used up · 2" }));
    expect(window.location.search).toBe("?used=true");
    expect(screen.queryByRole("combobox", { name: "Place" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Spools · 16" }));
    expect(shown()).toHaveLength(16);
  });

  test("a remembered place that no longer has spools is visible and clearable", async () => {
    const user = userEvent.setup();
    open("/filament/spools?place=Z99");
    const picker = await screen.findByRole("combobox", { name: "Place" });
    expect(shown()).toEqual([]);
    expect(within(picker).getByRole("option", { selected: true }).textContent).toBe("No spools at Z99");
    await user.selectOptions(picker, "All places");
    expect(shown()).toHaveLength(16);
  });
});

describe("My spools remembers its search and filters", () => {
  test("← My spools on a spool returns to the search, material and brand it was opened from", async () => {
    const user = userEvent.setup();
    openWithUsedUp("/filament/spools?q=jade&brand=Bambu+Lab");

    await user.click(await screen.findByRole("link", { name: "Jade White" }));
    await user.click(await screen.findByRole("link", { name: "← My spools" }));

    expect(window.location.search).toBe("?q=jade&brand=Bambu+Lab");
    expect((screen.getByRole("searchbox", { name: "Find a spool" }) as HTMLInputElement).value).toBe("jade");
    expect(pressed("Bambu Lab")).toBe("true");
  });

  test("the My spools section and the filament app's own address return to them too", async () => {
    const user = userEvent.setup();
    openWithUsedUp("/filament/spools?in=drying");

    await user.click(await screen.findByRole("link", { name: "Places" }));
    await user.click(await screen.findByRole("link", { name: "My spools" }));
    expect(window.location.search).toBe("?in=drying");

    act(() => window.history.pushState(null, "", "/filament"));
    act(() => window.dispatchEvent(new PopStateEvent("popstate")));
    await waitFor(() => expect(window.location.pathname + window.location.search).toBe("/filament/spools?in=drying"));
  });

  test("My spools' own section chip keeps what it shows now, not what it showed before", async () => {
    const user = userEvent.setup();
    openWithUsedUp("/filament/spools?brand=Bambu+Lab");

    await user.click(await screen.findByRole("button", { name: "All brands" }));

    expect(screen.getByRole("link", { name: "My spools" }).getAttribute("href")).toBe("/filament/spools");
  });

  test("Cancel on Import returns to the filters too", async () => {
    const user = userEvent.setup();
    openWithUsedUp("/filament/spools?brand=Bambu+Lab");

    await user.click(await screen.findByRole("link", { name: "Import spools" }));

    expect(screen.getByRole("link", { name: "Cancel" }).getAttribute("href")).toBe("/filament/spools?brand=Bambu+Lab");
  });

  test("showing every spool again is remembered as well", async () => {
    const user = userEvent.setup();
    openWithUsedUp("/filament/spools?brand=Bambu+Lab");

    await user.click(await screen.findByRole("button", { name: "All brands" }));
    await user.click(screen.getByRole("link", { name: "Jade White" }));
    await user.click(await screen.findByRole("link", { name: "← My spools" }));

    expect(window.location.search).toBe("");
  });
});

describe("coming back to My spools", () => {
  test("draws the spools it had at once, then the newer answer when it comes", async () => {
    const user = userEvent.setup();
    window.history.replaceState(null, "", "/filament/spools");
    const api = fakeApi({
      "GET /api/filament/spools": { body: shelf },
      "GET /api/filament/spools/used-up": { body: { spools: usedUp } },
    });
    render(<FilamentApp />);
    await user.click(await screen.findByRole("link", { name: "Jade White" }));

    let answer: (reply: { body: Shelf }) => void = () => {};
    api.route("GET /api/filament/spools", () => new Promise((resolve) => (answer = resolve)));
    await user.click(await screen.findByRole("link", { name: "← My spools" }));

    // Still being read again, yet the list is there.
    expect(screen.getByRole("link", { name: "Jade White" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Spools 16" })).toBeTruthy();
    const fewer = { ...shelf, counts: { ...shelf.counts, spools: 15 } };
    await act(async () => answer({ body: fewer }));
    expect(await screen.findByRole("button", { name: "Spools 15" })).toBeTruthy();
  });
});
