import { expect, test } from "bun:test";
import { open, screen, waitFor, within } from "../../../__tests__/fixture";
import { polyterra } from "../../../catalog/__tests__/fixtures";
import { navigate } from "../../../data/location";
import { archived, shelf } from "../../../my-spools/__tests__/fixtures";

const SHELF = "GET /api/filament/spools";
const USED = "GET /api/filament/spools/used-up";
const detail = `/filament/catalog/${polyterra.filament.id}`;
const path = "/filament/spools";
const routes = {
  [SHELF]: { body: shelf },
  [USED]: { body: { spools: [archived] } },
  [`GET /api/filament/catalog/filaments/${polyterra.filament.id}`]: { body: polyterra },
};

test("Used up keeps its spools under the error", async () => {
  const { api } = await open(`${path}?used=true`, routes);
  await screen.findByRole("region", { name: "Used up" });
  navigate("/filament/catalog");
  await screen.findByRole("searchbox", { name: "Search the catalog" });
  api.route(USED, { status: 503 });
  navigate(`${path}?used=true`);
  await waitFor(() =>
    expect(screen.getAllByRole("alert").map((alert) => alert.getAttribute("data-error"))).toEqual(["used_up_unread"]),
  );
  expect(
    within(screen.getByRole("region", { name: "Used up" }))
      .getByRole("link", { name: "Aqua Blue" })
      .getAttribute("href"),
  ).toBe(`${path}/J9KDS`);
});

test("a filament's page keeps your spools of it under the error", async () => {
  const { api } = await open(detail, routes);
  await screen.findByRole("region", { name: "Your spools" });
  navigate("/filament/catalog");
  await screen.findByRole("searchbox", { name: "Search the catalog" });
  api.route(SHELF, { status: 503 });
  navigate(detail);
  await waitFor(() =>
    expect(screen.getAllByRole("alert").map((alert) => alert.getAttribute("data-error"))).toEqual(["spools_unread"]),
  );
  const yours = within(screen.getByRole("region", { name: "Your spools" }));
  expect(yours.getByRole("link", { name: "Aqua Blue" }).getAttribute("href")).toBe(`${path}/K7Q2M`);
});

test("draws the spools it had at once, then the newer answer when it comes", async () => {
  const { api } = await open(path, routes, { narrow: false });
  await screen.findByRole("link", { name: "Prusa Orange" });
  navigate("/filament/catalog");
  await screen.findByRole("searchbox", { name: "Search the catalog" });
  const pending = Promise.withResolvers<{ body: unknown }>();
  api.route(SHELF, () => pending.promise);
  navigate(path);
  expect((await screen.findByRole("link", { name: "Prusa Orange" })).getAttribute("href")).toBe(`${path}/M2FZC`);
  pending.resolve({ body: { ...shelf, groups: shelf.groups.slice(0, 1), counts: { ...shelf.counts, spools: 2 } } });
  await screen.findByRole("button", { name: "Spools 2" });
  expect(screen.queryByRole("link", { name: "Prusa Orange" })).toBeNull();
});
