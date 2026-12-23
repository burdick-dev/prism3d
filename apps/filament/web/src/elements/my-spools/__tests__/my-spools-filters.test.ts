import { afterEach, expect, test } from "bun:test";
import { open, screen, waitFor, within } from "../../../__tests__/fixture";
import { navigate } from "../../../data/location";
import type { Group, Shelf } from "../../../data/spools";
import { archived, empty, filament, listed, place } from "../../../my-spools/__tests__/fixtures";

afterEach(() => {
  document.body.replaceChildren();
  window.sessionStorage.clear();
});

const B = "Bambu Lab";
const P = "Polymaker";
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
    filament: filament(B, "PLA Basic"),
    spools: [
      listed("A2XKN", "Jade White", { place: place("ams", "H2C AMS A", "A42"), seller: "Amazon" }),
      listed("B2RTK", "Cyan", { place: place("external", "H2C external", "E42") }),
    ],
  },
  { filament: filament("Elegoo", "Rapid PETG", "PETG"), spools: [listed("D4GKR", "Red"), listed("G6YHT", "Lime")] },
  { filament: filament("eSun", "PLA+"), spools: [listed("E5NHT", "Pine Green")] },
  { filament: filament("Overture", "Matte PLA", "PLA", ""), spools: [listed("F6WQB", "Rock")] },
  {
    filament: filament(P, "PolyTerra PLA"),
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
const inventory: Shelf = {
  ...empty,
  counts: { spools: 16, in_printers: 2, drying: 1, running_low: 1, used_up: 2, on_order: 0 },
  groups,
};
const elegoo: Shelf = {
  ...empty,
  counts: { ...empty.counts, spools: 3 },
  groups: [
    { filament: filament("Anycubic", "PLA"), spools: [listed("C3MWP", "Grey")] },
    { filament: filament("ELEGOO", "Rapid PETG", "PETG"), spools: [listed("D4GKR", "Red")] },
    { filament: filament("Elegoo ", "PLA", "PLA", ""), spools: [listed("G6YHT", "Lime")] },
  ],
};
const used = [
  { ...archived, code: "W7XQA", color: listed("W7XQA", "Old Green").color, filament: filament(B, "PLA Basic") },
  { ...archived, code: "Z8KRT", color: listed("Z8KRT", "Old Rose").color, filament: filament(P, "PolyTerra PLA") },
];
const path = "/filament/spools";
async function stock(search = "", body = inventory, options: Parameters<typeof open>[2] = {}) {
  const view = await open(
    path + search,
    {
      "GET /api/filament/spools": { body },
      "GET /api/filament/spools/used-up": { body: { spools: used } },
      "GET /api/filament/spools/on-order": { body: { spools: [] } },
    },
    { narrow: false, ...options },
  );
  await screen.findAllByRole("button", { name: `Spools ${body.counts.spools}` });
  return view;
}

const shown = () =>
  screen.queryAllByRole("listitem").map((row) => within(row).getAllByRole("link")[0]?.textContent?.trim());
const button = (name: string) => screen.getByRole("button", { name });
const pressed = (name: string) => button(name).getAttribute("aria-pressed");
const picker = () => screen.getByRole<HTMLSelectElement>("combobox", { name: "Place" });
const searchbox = () => screen.getByRole("searchbox", { name: "Find a spool" });
const chips = (name: string) =>
  within(screen.getByRole("group", { name }))
    .getAllByRole("button")
    .map((chip) => chip.textContent?.trim());

test("In printers shows the spools in an AMS or on an external holder; choosing it again shows every spool", async () => {
  const { user } = await stock();
  await user.click(button("In printers 2"));
  expect(shown()).toEqual(["Jade White", "Cyan"]);
  expect(window.location.search).toBe("?in=printers");
  expect(pressed("In printers 2")).toBe("true");
  expect(pressed("Spools · 16")).toBe("false");
  await user.click(button("In printers 2"));
  expect(shown()).toHaveLength(16);
  expect(window.location.search).toBe("");
  expect(pressed("Spools 16")).toBe("true");
});

test("old Drying links show In dryers, and a Show chip clears it", async () => {
  const { user } = await stock("?in=drying");
  expect(shown()).toEqual(["Grey"]);
  expect(pressed("In dryers 1")).toBe("true");
  await user.click(button("Running low · 1"));
  expect(shown()).toEqual(["Black"]);
  expect(window.location.search).toBe("?low=true");
  expect(pressed("Running low 1")).toBe("true");
});

test("Running low shows what the Running low chip shows, and Spools shows every spool again", async () => {
  const { user } = await stock("?in=printers");
  await user.click(button("Running low 1"));
  expect(shown()).toEqual(["Black"]);
  expect(pressed("Running low · 1")).toBe("true");
  await user.click(button("Spools 16"));
  expect(shown()).toHaveLength(16);
});

test("Back returns to the tile chosen before", async () => {
  const { user } = await stock();
  await user.click(button("In printers 2"));
  await user.click(button("In dryers 1"));
  expect(shown()).toEqual(["Grey"]);
  window.history.back();
  await waitFor(() => expect(shown()).toEqual(["Jade White", "Cyan"]));
  expect(pressed("In printers 2")).toBe("true");
});

test("on a phone the tiles filter too, and the first chip reads Spools", async () => {
  const { user } = await stock("", inventory, { narrow: true });
  await user.click(button("In dryers 1"));
  expect(shown()).toEqual(["Grey"]);
  expect(chips("Show")).toEqual(["Spools 16", "Low 1", "Used up 2"]);
  expect(screen.queryByRole("group", { name: "Brand" })).toBeNull();
  await user.selectOptions(picker(), "S42");
  expect(shown()).toEqual(["Aqua Blue"]);
});

test("the five brands with the most spools, ties by name, and the rest under More brands", async () => {
  const { user } = await stock();
  expect(chips("Brand")).toEqual(["All brands", P, "Anycubic", B, "Elegoo", "Prusament", "More brands ▾"]);
  await user.click(button("More brands ▾"));
  expect(screen.getAllByRole("menuitem").map((item) => item.textContent)).toEqual(["eSun", "Overture", "Sunlu"]);
});

test("a brand and a material narrow the list together, kept in the address", async () => {
  const { user } = await stock();
  await user.click(button(B));
  expect(shown()).toEqual(["Jade White", "Cyan"]);
  expect(window.location.search).toBe("?brand=Bambu+Lab");
  await user.click(button("Prusament"));
  await user.click(button("PLA"));
  expect(shown()).toEqual([]);
  await user.click(button("PETG"));
  expect(shown()).toEqual(["Orange", "Galaxy Black"]);
  expect(window.location.search).toBe("?material=PETG&brand=Prusament");
});

test("a brand from More brands shows on its chip while chosen", async () => {
  const { user } = await stock();
  await user.click(button("More brands ▾"));
  await user.click(screen.getByRole("menuitem", { name: "Overture" }));
  expect(shown()).toEqual(["Rock"]);
  expect(window.location.search).toBe("?brand=Overture");
  expect(screen.queryByRole("menu")).toBeNull();
  expect(button("Overture ▾").getAttribute("aria-expanded")).toBe("false");
  await user.click(button("All brands"));
  expect(shown()).toHaveLength(16);
});

test("brands that differ only by letter case are one brand, by the catalog's spelling on a tie", async () => {
  const { user } = await stock("", elegoo);
  expect(chips("Brand")).toEqual(["All brands", "ELEGOO", "Anycubic"]);
  await user.click(button("ELEGOO"));
  expect(shown()).toEqual(["Red", "Lime"]);
  expect(window.location.search).toBe("?brand=ELEGOO");
});

test("the brand in the address matches ignoring letter case", async () => {
  await stock("?brand=elegoo", elegoo);
  expect(shown()).toEqual(["Red", "Lime"]);
  expect(pressed("ELEGOO")).toBe("true");
});

test("closing More brands by keyboard puts focus back on its chip", async () => {
  const { user } = await stock();
  await user.click(button("More brands ▾"));
  await user.tab();
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(button("More brands ▾"));
  await user.click(button("More brands ▾"));
  await user.tab();
  await user.keyboard("{Enter}");
  expect(window.location.search).toBe("?brand=eSun");
  expect(document.activeElement).toBe(button("eSun ▾"));
});

test("a chosen brand no spool has leaves All brands to go back by", async () => {
  const { user } = await stock("?brand=Overture", { ...inventory, groups: groups.slice(0, 1) });
  expect(shown()).toEqual([]);
  await user.click(button("All brands"));
  expect(shown()).toEqual(["Yellow", "Ivory"]);
});

test("Used up keeps the material and brand chips, and they narrow it", async () => {
  const { user } = await stock("?used=true");
  await screen.findByRole("region", { name: "Used up" });
  await user.click(button(B));
  expect(shown()).toEqual(["Old Green"]);
  await user.click(button("PETG"));
  expect(shown()).toEqual([]);
});

test.each([
  ["amazon", ["Yellow", "Jade White"]],
  ["112-4471", ["Sakura Pink"]],
])("finds spools by seller or order number (%s)", async (term, results) => {
  const { user } = await stock();
  await user.type(searchbox(), term);
  expect(shown()).toEqual(results);
});

test.each([
  ["rapid petg", ["Red", "Lime"]],
  ["j9kds", ["Sakura Pink"]],
  ["#9", []],
])("finds spools by filament and by code in lower case, and no longer by a number (%s)", async (term, results) => {
  const { user } = await stock();
  await user.type(searchbox(), term);
  expect(shown()).toEqual(results);
});

test("says what it searches by in an ⓘ tip, shown on focus and hidden by Escape", async () => {
  const { user } = await stock();
  expect(screen.queryByRole("tooltip")).toBeNull();
  await user.click(searchbox());
  await user.tab();
  const info = button("What you can search by");
  const tip = screen.getByRole("tooltip");
  expect(document.activeElement).toBe(info);
  expect(searchbox().getAttribute("aria-describedby")).toBe(tip.id);
  expect(info.getAttribute("aria-describedby")).toBe(tip.id);
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("tooltip")).toBeNull();
  expect(document.activeElement).toBe(info);
});

test("on a touch screen a tap opens the search tip and a second tap closes it", async () => {
  const { user } = await stock();
  const info = button("What you can search by");
  await user.pointer({ keys: "[TouchA]", target: info });
  expect(info.getAttribute("aria-describedby")).toBe(screen.getByRole("tooltip").id);
  await user.pointer({ keys: "[TouchA]", target: info });
  expect(screen.queryByRole("tooltip")).toBeNull();
});

test("counts only what the search, material and brand let through, and leaves out a choice with none", async () => {
  await stock("?brand=Bambu+Lab&material=PLA");
  await waitFor(() => expect(chips("Show")).toEqual(["Spools · 2", "In printers · 2", "Used up · 1"]));
  expect(pressed("Spools 16")).toBe("false");
  expect(pressed("Spools · 2")).toBe("true");
});

test("a search unchooses the tiles, and clearing it chooses the tile again", async () => {
  const { user } = await stock("?in=drying");
  expect(pressed("In dryers 1")).toBe("true");
  await user.type(searchbox(), "grey");
  expect(pressed("In dryers 1")).toBe("false");
  expect(pressed("In dryers · 1")).toBe("true");
  await user.clear(searchbox());
  expect(pressed("In dryers 1")).toBe("true");
});

test("a search only used-up spools match shows only Used up", async () => {
  const { user } = await stock();
  await user.type(searchbox(), "old rose");
  expect(chips("Show")).toEqual(["Used up · 1"]);
});

test.each([
  ["?material=PLA", "false"],
  ["?brand=&material=", "true"],
])("only nonempty material and brand filters unchoose a tile (%s)", async (search, expected) => {
  await stock(search);
  expect(pressed("Spools 16")).toBe(expected);
});

test("a tile starts over: it clears search, material, brand and place before its own filter", async () => {
  const { user } = await stock("?q=jade&material=PLA&brand=Bambu+Lab&place=A42");
  await user.click(button("In dryers 1"));
  expect(window.location.search).toBe("?in=dryers");
  expect(shown()).toEqual(["Grey"]);
});

test("each place appears once across groups and spots, with the place code kept in the address", async () => {
  const cabinet = place("cabinet", "Dry box", "B42");
  const { user } = await stock("", {
    ...inventory,
    groups: [
      ...groups,
      { filament: filament("A", "PLA"), spools: [listed("P3X7K", "Coral", { place: cabinet })] },
      { filament: filament("B", "PLA"), spools: [listed("X7KV2", "Peach", { place: { ...cabinet, row: 2 } })] },
    ],
  });
  expect(
    within(picker())
      .getAllByRole("option")
      .map((option) => option.textContent),
  ).toEqual(["All places", "Holding", "Dry box", "H2C AMS A", "H2C external", "Shelf A", "Sunlu S4"]);
  await user.selectOptions(picker(), "B42");
  expect(window.location.search).toBe("?place=B42");
  expect(shown()).toEqual(["Coral", "Peach"]);
  expect(chips("Show")).toEqual(["Spools · 2", "Used up · 2"]);
  await user.selectOptions(picker(), "");
  expect(shown()).toHaveLength(18);
});

test("Holding means unplaced and combines with search, brand, material and low stock", async () => {
  const { user } = await stock("?q=poly&material=PLA&brand=Polymaker");
  await user.selectOptions(picker(), "holding");
  expect(shown()).toEqual(["Black", "Sakura Pink"]);
  await user.click(button("Running low · 1"));
  expect(shown()).toEqual(["Black"]);
  expect(window.location.search).toBe("?q=poly&material=PLA&brand=Polymaker&place=holding&low=true");
  await user.selectOptions(picker(), "");
  expect(window.location.search).toBe("?q=poly&material=PLA&brand=Polymaker&low=true");
});

test("places with the same name, even Holding, can be picked separately", async () => {
  const { user } = await stock("", {
    ...empty,
    counts: { ...empty.counts, spools: 4, drying: 2 },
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
  });
  await user.click(button("In dryers 2"));
  expect(shown()).toEqual(["Coral", "Peach"]);
  expect(
    within(picker())
      .getAllByRole("option")
      .map((option) => option.textContent),
  ).toEqual(["All places", "Holding", "Dry box · D42", "Dry box · D43", "Holding · S42"]);
  await user.selectOptions(picker(), "D43");
  expect(shown()).toEqual(["Peach"]);
  await user.selectOptions(picker(), "holding");
  expect(shown()).toEqual(["Ivory"]);
  await user.selectOptions(picker(), "S42");
  expect(shown()).toEqual(["Yellow"]);
});

test("a place narrows a matching Show filter and replaces an incompatible one", async () => {
  const { user } = await stock("?material=PLA");
  await user.click(button("In dryers · 1"));
  await user.selectOptions(picker(), "D42");
  expect(window.location.search).toBe("?material=PLA&in=dryers&place=D42");
  expect(pressed("In dryers · 1")).toBe("true");
  await user.selectOptions(picker(), "E42");
  expect(shown()).toEqual(["Cyan"]);
  expect(window.location.search).toBe("?material=PLA&place=E42");
  window.history.back();
  await waitFor(() => expect(shown()).toEqual(["Grey"]));
  expect(picker().value).toBe("D42");
});

test("Used up drops the place rather than treating archived spools as Holding", async () => {
  const { user } = await stock("?place=holding");
  await user.click(await screen.findByRole("button", { name: "Used up · 2" }));
  expect(window.location.search).toBe("?used=true");
  expect(screen.queryByRole("combobox", { name: "Place" })).toBeNull();
  await user.click(button("Spools · 16"));
  expect(shown()).toHaveLength(16);
});

test("a remembered place that no longer has spools is visible and clearable", async () => {
  const { user } = await stock("?place=Z99");
  expect(shown()).toEqual([]);
  expect(within(picker()).getByRole("option", { selected: true }).getAttribute("value")).toBe("Z99");
  await user.selectOptions(picker(), "");
  expect(shown()).toHaveLength(16);
});

test("the My spools section and the filament app's own address return to the filters", async () => {
  await stock("?in=drying");
  navigate("/filament/catalog");
  await screen.findByRole("searchbox", { name: "Search the catalog" });
  expect(screen.getByRole("link", { name: "My spools" }).getAttribute("href")).toBe(`${path}?in=drying`);
  navigate("/filament");
  await screen.findByRole("link", { name: "Grey" });
  expect(window.location.pathname + window.location.search).toBe(`${path}?in=drying`);
});

test("My spools' own section chip keeps what it shows now, not what it showed before", async () => {
  const { user } = await stock("?brand=Bambu+Lab");
  await user.click(button("All brands"));
  expect(screen.getByRole("link", { name: "My spools" }).getAttribute("href")).toBe(path);
});

test("Cancel on Import returns to the filters too", async () => {
  const { user } = await stock("?brand=Bambu+Lab");
  await user.click(screen.getByRole("link", { name: "Import spools" }));
  expect((await screen.findByRole("link", { name: "Cancel" })).getAttribute("href")).toBe(`${path}?brand=Bambu+Lab`);
});

test("showing every spool again is remembered as well", async () => {
  const { user } = await stock("?in=drying");
  await user.click(button("Spools 16"));
  navigate("/filament/catalog");
  await screen.findByRole("searchbox", { name: "Search the catalog" });
  expect(screen.getByRole("link", { name: "My spools" }).getAttribute("href")).toBe(path);
});

test("standalone ignores the printer filter without losing the inventory search", async () => {
  await stock("?in=printers&q=ivory", inventory, { standalone: true });
  expect(shown()).toEqual(["Ivory"]);
  expect(screen.queryByRole("button", { name: "In printers 2" })).toBeNull();
  navigate("/filament/catalog");
  await screen.findByRole("searchbox", { name: "Search the catalog" });
  expect(screen.getByRole("link", { name: "My spools" }).getAttribute("href")).toBe(`${path}?q=ivory`);
});
