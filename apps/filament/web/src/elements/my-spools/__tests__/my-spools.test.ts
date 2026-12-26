import { afterEach, expect, test } from "bun:test";
import { open, screen, waitFor, within } from "../../../__tests__/fixture";
import type { Suggestion } from "../../../data/linking";
import type { Shelf } from "../../../data/spools";
import { archived, empty, filament, listed, ordered, shelf } from "../../../my-spools/__tests__/fixtures";

afterEach(() => {
  document.body.replaceChildren();
  window.sessionStorage.clear();
});

const SHELF = "GET /api/filament/spools";
const USED = "GET /api/filament/spools/used-up";
const ORDERS = "GET /api/filament/spools/on-order";
const LINKS = "GET /api/filament/spools/links";
const path = "/filament/spools";

const start = "Start your filament inventory";
const openStock = (search = "", data: Shelf = shelf, narrow = false) =>
  open(
    path + search,
    {
      [SHELF]: { body: data },
      [USED]: { body: { spools: [archived] } },
      [ORDERS]: { body: { spools: [] } },
    },
    { narrow },
  );

const shown = () => screen.queryAllByRole("listitem").map((item) => within(item).getAllByRole("link")[0]?.textContent);

test("/filament opens my spools, grouped by filament, with the counts", async () => {
  await open("/filament", { [SHELF]: { body: shelf } }, { narrow: false });
  const group = within(await screen.findByRole("region", { name: "Polymaker PolyTerra PLA" }));
  expect(window.location.pathname).toBe(path);
  expect(screen.getByRole("link", { name: "My spools" }).getAttribute("aria-current")).toBe("page");
  expect(shown()).toEqual(["Aqua Blue", "Black", "Prusa Orange"]);
  expect(group.getAllByRole("listitem")).toHaveLength(2);
  expect(group.getByRole("link", { name: "Aqua Blue" }).getAttribute("href")).toBe(`${path}/K7Q2M`);
  for (const [name, on] of [
    ["Spools 3", "true"],
    ["In printers 1", "false"],
    ["In dryers 0", "false"],
    ["Running low 1", "false"],
  ] as const) {
    expect(screen.getByRole("button", { name }).getAttribute("aria-pressed")).toBe(on);
  }
});

test("a spool's row opens its page, and its back link returns", async () => {
  const { user } = await openStock();
  await user.click(await screen.findByRole("link", { name: "Aqua Blue" }));
  expect(window.location.pathname).toBe(`${path}/K7Q2M`);
  window.history.back();
  await screen.findByRole("region", { name: "Prusament PETG" });
  expect(window.location.pathname).toBe(path);
});

test("the search, a material and running low narrow the spools, kept in the address", async () => {
  const { user } = await openStock();
  const search = await screen.findByRole("searchbox", { name: "Find a spool" });
  await user.type(search, "m2fzc");
  expect(shown()).toEqual(["Prusa Orange"]);
  expect(window.location.search).toBe("?q=m2fzc");
  await user.clear(search);
  await user.click(await screen.findByRole("button", { name: "PLA" }));
  expect(screen.queryByRole("region", { name: "Prusament PETG" })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Running low · 1" }));
  expect(shown()).toEqual(["Black"]);
  expect(window.location.search).toBe("?material=PLA&low=true");
  await user.type(search, "nothing like it");
  expect(shown()).toEqual([]);
});

test("empty inventory links to Catalog in place and opens source credits externally", async () => {
  const url = "https://example.org/catalog";
  await openStock("", { ...empty, attribution: `Source (${url}).` });
  const catalog = await screen.findByRole("link", { name: "Find a filament in the catalog to add one" });
  expect(catalog.getAttribute("href")).toBe("/filament/catalog");
  expect(catalog.hasAttribute("target")).toBe(false);
  const credit = within(screen.getByRole("contentinfo")).getByRole("link", { name: url });
  expect(credit.getAttribute("href")).toBe(url);
  expect(credit.getAttribute("target")).toBe("_blank");
  expect(credit.getAttribute("rel")).toBe("noreferrer");
});

test("says so when the spools cannot be read", async () => {
  await open(path, { [SHELF]: { status: 500 } });
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("spools_unread");
});

test("the first spool can start in the catalog, an export file or the custom form", async () => {
  await open("/filament", { [SHELF]: { body: empty } }, { standalone: true, narrow: false });
  const card = within(await screen.findByRole("region", { name: start }));
  expect(card.getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual([
    "/filament/catalog",
    "/filament/import",
    `${path}/new?custom`,
  ]);
  expect(screen.getByRole("link", { name: "Add a spool" }).getAttribute("href")).toBe(`${path}/new`);
  expect(screen.queryByRole("searchbox")).toBeNull();
});

test("a phone shows the empty state for a Guest", async () => {
  await open(path, { [SHELF]: { body: empty } }, { standalone: true, narrow: true, access: { role: "guest" } });
  expect((await screen.findByRole("link", { name: "Sign in" })).getAttribute("href")).toBe(
    "/login?next=%2Ffilament%2Fspools",
  );
  expect(screen.queryByRole("region", { name: start })).toBeNull();
  expect(screen.queryByRole("link", { name: /Add|Import/ })).toBeNull();
});

test("a phone shows the empty state for a Member", async () => {
  await open(path, { [SHELF]: { body: empty } }, { standalone: true, narrow: true });
  await screen.findByRole("region", { name: start });
  expect(screen.getByRole("link", { name: "+ Add" }).getAttribute("href")).toBe(`${path}/new`);
  expect(screen.getByRole("link", { name: "Import spools" }).getAttribute("href")).toBe("/filament/import");
});

test("orders without stock still reach the On order list, not first run", async () => {
  const { user } = await open(
    path,
    {
      [SHELF]: { body: { ...empty, counts: { ...empty.counts, on_order: 3 } } },
      [ORDERS]: { body: { spools: ordered } },
    },
    { standalone: true, narrow: false },
  );
  await user.click(await screen.findByRole("button", { name: "On order · 3" }));
  await screen.findByRole("link", { name: "Ocean Blue" });
  expect(screen.queryByRole("region", { name: start })).toBeNull();
});

test("first run does not replace a bookmark for used up spools", async () => {
  await open(
    `${path}?used=true`,
    { [SHELF]: { body: empty }, [USED]: { body: { spools: [archived] } } },
    { standalone: true },
  );
  const list = within(await screen.findByRole("region", { name: "Used up" }));
  expect(list.getByRole("link", { name: "Aqua Blue" }).getAttribute("href")).toBe(`${path}/J9KDS`);
  expect(screen.queryByRole("region", { name: start })).toBeNull();
});

test("a failed shelf read does not look like an empty installation", async () => {
  await open(path, { [SHELF]: { status: 503 } }, { standalone: true });
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("spools_unread");
  expect(screen.queryByRole("region", { name: start })).toBeNull();
});

test("Used up lists archived spools newest first, kept in the address", async () => {
  const { user } = await open(
    path,
    {
      [SHELF]: { body: shelf },
      [USED]: { body: { spools: [archived, { ...archived, id: "old", code: "B9DSK", archived_at: "2026-10-10" }] } },
    },
    { narrow: false },
  );
  await user.click(await screen.findByRole("button", { name: "Used up · 2" }));
  const used = within(await screen.findByRole("region", { name: "Used up" }));
  expect(used.getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual([
    `${path}/J9KDS`,
    `${path}/B9DSK`,
  ]);
  expect(window.location.search).toBe("?used=true");
});

test("My spools lists unnamed filament under Filament to be chosen, with Choose a match", async () => {
  await openStock("", {
    ...shelf,
    groups: [
      ...shelf.groups,
      {
        filament: null,
        to_choose: true,
        spools: [listed("P7Q3K", "Ocean Blue", { color: null, to_choose: "Ocean Blue" })],
      },
    ],
  });
  const group = within(await screen.findByRole("region", { name: "Filament to be chosen" }));
  expect(group.getByRole("link", { name: "Ocean Blue" }).getAttribute("href")).toBe(`${path}/P7Q3K`);
  expect(group.getByRole("link", { name: "Choose a match →" }).getAttribute("href")).toBe(`${path}/P7Q3K?choose`);
});

test("filament cards keep list order in the page, for the keyboard and a screen reader", async () => {
  const groups = ["Long", "Basic", "Matte", "Silk"].map((name, index) => ({
    filament: filament("Bambu Lab", name),
    spools: [listed(`CARD${index}`, "Black")],
  }));
  await openStock("", { ...shelf, groups });
  await screen.findByRole("heading", { name: "Bambu Lab Silk" });
  expect(screen.getAllByRole("heading", { level: 2 }).map((heading) => heading.textContent)).toEqual([
    "Bambu Lab Long",
    "Bambu Lab Basic",
    "Bambu Lab Matte",
    "Bambu Lab Silk",
  ]);
});

test("one suggestion strip links them together, a row for each value they have", async () => {
  const suggestion: Suggestion = {
    color: { id: "dark-gray", name: "Dark Gray", hex: "#303030", hexes: [], transmission_distance: null },
    filament: filament("ELEGOO", "PLA Sparkle"),
    spools: ["N5RKA", "Q5DMX", "T6WAE"],
    rows: [
      { key: "filament.bed", spool: { min: 60, max: 60 }, catalog: { min: 50, max: 60 }, spools: ["N5RKA", "Q5DMX"] },
      { key: "filament.bed", spool: { min: 55, max: 55 }, catalog: { min: 50, max: 60 }, spools: ["T6WAE"] },
    ],
  };
  let linked = false;
  const { user } = await open(
    path,
    {
      [SHELF]: () => ({ body: linked ? { ...shelf, counts: { ...shelf.counts, spools: 4 } } : shelf }),
      [LINKS]: () => ({ body: linked ? [] : [suggestion] }),
      "POST /api/filament/spools/link": ({ body }) => {
        expect(body).toEqual({
          color_id: "dark-gray",
          spools: ["N5RKA", "Q5DMX", "T6WAE"],
          choices: [
            { key: "filament.bed", spool: { min: 60, max: 60 }, catalog: { min: 50, max: 60 }, keep: "spool" },
            { key: "filament.bed", spool: { min: 55, max: 55 }, catalog: { min: 50, max: 60 }, keep: "catalog" },
          ],
        });
        linked = true;
        return { body: { spools: [] } };
      },
    },
    { narrow: false },
  );
  const strip = within(await screen.findByRole("region", { name: "3 custom spools are now in the catalog" }));
  await user.click(strip.getByRole("button", { name: "Review and link" }));
  const dialog = within(await screen.findByRole("dialog"));
  expect(dialog.getAllByRole("radiogroup", { name: "Bed" })).toHaveLength(2);
  await user.click(dialog.getByRole("radio", { name: "60 °C on N5RKA, Q5DMX" }));
  await user.click(dialog.getByRole("button", { name: "Link" }));
  await screen.findByRole("button", { name: "Spools 4" });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(screen.queryByRole("region", { name: "3 custom spools are now in the catalog" })).toBeNull();
});
