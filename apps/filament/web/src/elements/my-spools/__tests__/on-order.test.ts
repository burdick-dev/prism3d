import { afterEach, expect, test } from "bun:test";
import { open, screen, within } from "../../../__tests__/fixture";
import { ordered, shelf } from "../../../my-spools/__tests__/fixtures";

afterEach(() => document.body.replaceChildren());
const path = "/filament/spools";
const ORDERS = "GET /api/filament/spools/on-order";
const routes = { "GET /api/filament/spools": { body: shelf }, [ORDERS]: { body: { spools: ordered } } };
const shows = (search = "?ordered=true") => open(path + search, routes, { narrow: false });
const orders = async () => within(await screen.findByRole("region", { name: "On order" }));

test("the chip lists the spools awaiting delivery, each to open or receive", async () => {
  const { user } = await shows("");
  await user.click(await screen.findByRole("button", { name: "On order · 3" }));
  const show = within(screen.getByRole("group", { name: "Show" }));
  const list = await orders();
  expect(window.location.search).toBe("?ordered=true");
  expect(list.getAllByRole("listitem").map((row) => within(row).getAllByRole("link")[0]?.getAttribute("href"))).toEqual(
    [`${path}/J4DWT`, `${path}/P7Q3K`, `${path}/Z8RTM`],
  );
  expect(list.getByRole("link", { name: "Receive P7Q3K" }).getAttribute("href")).toBe("/filament/receive?spools=P7Q3K");
  expect(show.getByRole("button", { name: "On order · 3" }).getAttribute("aria-pressed")).toBe("true");
  expect(show.getByRole("button", { name: "Spools · 3" }).getAttribute("aria-pressed")).toBe("false");
  expect(screen.queryByRole("link", { name: "Aqua Blue" })).toBeNull();
});

test("an address with other filters too shows only On order in use", async () => {
  await shows("?ordered=true&in=printers&low=true");
  await orders();
  const show = within(screen.getByRole("group", { name: "Show" }));
  for (const name of ["In printers · 1", "Running low · 1"]) {
    expect(show.getByRole("button", { name }).getAttribute("aria-pressed")).toBe("false");
  }
});

test("Select spools to receive receives the ones chosen together; Cancel goes back", async () => {
  const { user } = await shows();
  const list = await orders();
  await user.click(list.getByRole("button", { name: "Select spools to receive" }));
  const ocean = list.getByRole("checkbox", { name: "Select P7Q3K, Ocean Blue" });
  await user.click(ocean);
  await user.click(list.getByRole("checkbox", { name: "Select J4DWT, PLA Basic · Jade White" }));
  await user.click(ocean);
  await user.click(list.getByRole("checkbox", { name: "Select Z8RTM, PLA Basic · Jade White" }));
  expect(list.getByRole("link", { name: "Receive 2 spools" }).getAttribute("href")).toBe(
    "/filament/receive?spools=J4DWT,Z8RTM",
  );
  await user.click(list.getByRole("button", { name: "Cancel" }));
  expect(list.queryByRole("checkbox")).toBeNull();
  expect(list.getByRole("link", { name: "Receive P7Q3K" }).getAttribute("href")).toBe("/filament/receive?spools=P7Q3K");
});

test("the search finds a spool by what it was sold as, and says when none matches", async () => {
  const { user } = await shows("?ordered=true&q=ocean");
  const list = await orders();
  expect(list.getAllByRole("listitem")).toHaveLength(1);
  expect(list.getByRole("link", { name: "Ocean Blue" }).getAttribute("href")).toBe(`${path}/P7Q3K`);
  expect(list.queryByRole("button", { name: "Select spools to receive" })).toBeNull();
  const search = screen.getByRole("searchbox", { name: "Find a spool" });
  await user.clear(search);
  await user.type(search, "nothing like it");
  expect(list.queryByRole("listitem")).toBeNull();
});

test("a search that leaves one spool keeps the selection's Receive and Cancel", async () => {
  const { user } = await shows();
  const list = await orders();
  await user.click(list.getByRole("button", { name: "Select spools to receive" }));
  await user.click(list.getByRole("checkbox", { name: "Select P7Q3K, Ocean Blue" }));
  await user.type(screen.getByRole("searchbox", { name: "Find a spool" }), "ocean");
  expect(list.getAllByRole("listitem")).toHaveLength(1);
  expect(list.getByRole("link", { name: "Receive 1 spool" }).getAttribute("href")).toBe(
    "/filament/receive?spools=P7Q3K",
  );
  await user.click(list.getByRole("button", { name: "Cancel" }));
  expect(list.queryByRole("checkbox")).toBeNull();
});

test("with nothing on order, it says so", async () => {
  await open(`${path}?ordered=true`, { ...routes, [ORDERS]: { body: { spools: [] } } });
  expect((await orders()).queryByRole("listitem")).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a list that cannot be read says so", async () => {
  await open(`${path}?ordered=true`, { ...routes, [ORDERS]: { status: 500 } });
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("on_order_unread");
  expect(screen.queryByRole("region", { name: "On order" })).toBeNull();
});

test("Guests can open on-order spools but cannot receive one or select several", async () => {
  await open(`${path}?ordered=true`, routes, { access: { role: "guest" } });
  const list = await orders();
  expect(list.getByRole("link", { name: "Ocean Blue" }).getAttribute("href")).toBe(`${path}/P7Q3K`);
  expect(list.getAllByRole("listitem")).toHaveLength(3);
  expect(list.queryByRole("link", { name: /^Receive/ })).toBeNull();
  expect(list.queryByRole("button", { name: /receive/i })).toBeNull();
});
