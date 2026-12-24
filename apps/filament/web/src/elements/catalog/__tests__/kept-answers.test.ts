import { expect, test } from "bun:test";
import type { Access } from "@prism3d/shared/runtime";
import { open, screen, waitFor } from "../../../__tests__/fixture";
import { card, overview, page, polyterra } from "../../../catalog/__tests__/fixtures";
import { navigate } from "../../../data/location";

const path = "/filament/catalog";
const SEARCH = "GET /api/filament/catalog/filaments";
const OVERVIEW = "GET /api/filament/catalog";
const rows = page([card("pla", "PolyTerra PLA")], 2);
const more = () => screen.getByRole<HTMLButtonElement>("button", { name: "Show more" });

test("the catalog draws the filaments it found at once, while the search is read again", async () => {
  const { api } = await open(`${path}?q=terra`, {
    [OVERVIEW]: { body: overview },
    [SEARCH]: { body: rows },
    "GET /api/filament/catalog/filaments/pla": { body: polyterra },
  });
  const link = await screen.findByRole("link", { name: "PolyTerra PLA" });
  navigate(`${path}/pla`);
  await screen.findByRole("heading", { level: 1, name: "PolyTerra PLA" });
  const pending = Promise.withResolvers<{ body: unknown }>();
  api.route(SEARCH, () => pending.promise);
  navigate(`${path}?q=terra`);
  expect((await screen.findByRole("link", { name: "PolyTerra PLA" })).getAttribute("href")).toBe(
    link.getAttribute("href"),
  );
  pending.resolve({ body: page([card("new", "New Terra")]) });
  expect((await screen.findByRole("link", { name: "New Terra" })).getAttribute("href")).toBe(`${path}/new`);
});

test("Show more waits while a change notice refreshes an unchanged search result", async () => {
  let stream: ReturnType<Awaited<ReturnType<typeof open>>["api"]["stream"]> | undefined;
  const { api } = await open(
    path,
    { [OVERVIEW]: { body: overview }, [SEARCH]: { body: rows } },
    {
      beforeMount: (api) => {
        stream = api.stream("/api/filament/events");
      },
    },
  );
  await screen.findByRole("link", { name: "PolyTerra PLA" });
  stream?.open();
  await waitFor(() => expect(more().disabled).toBe(false));
  const original = screen.getByRole("link", { name: "PolyTerra PLA" });
  const pending = Promise.withResolvers<{ body: unknown }>();
  api.route(SEARCH, () => pending.promise);
  stream?.send("spools", { ids: ["D4GKR"] });
  await waitFor(() => expect(more().disabled).toBe(true));
  expect(screen.getByRole("link", { name: "PolyTerra PLA" })).toBe(original);
  pending.resolve({ body: rows });
  await waitFor(() => expect(more().disabled).toBe(false));
  expect(screen.getByRole("link", { name: "PolyTerra PLA" })).toBe(original);
});

test("a changed first-page length discards offsets that no longer join its results", async () => {
  let stream: ReturnType<Awaited<ReturnType<typeof open>>["api"]["stream"]> | undefined;
  const initial = page([card("one", "First"), card("two", "Second")], 4);
  const { api, user } = await open(
    path,
    {
      [OVERVIEW]: { body: overview },
      [SEARCH]: ({ query }) => ({
        body: new URLSearchParams(query).get("offset") === "2" ? page([card("old", "Old third")], 4, 2) : initial,
      }),
    },
    {
      beforeMount: (fixture) => {
        stream = fixture.stream("/api/filament/events");
      },
    },
  );
  await user.click(await screen.findByRole("button", { name: "Show more" }));
  await screen.findByRole("link", { name: "Old third" });
  api.route(SEARCH, ({ query }) => ({
    body:
      new URLSearchParams(query).get("offset") === "1"
        ? page([card("current", "Current second")], 2, 1)
        : page([card("updated", "Updated first")], 2),
  }));
  stream?.send("spools", { ids: ["K7Q2M"] });
  await screen.findByRole("link", { name: "Updated first" });
  await waitFor(() => expect(more().disabled).toBe(false));
  expect(screen.queryByRole("link", { name: "Old third" })).toBeNull();
  await user.click(more());
  await screen.findByRole("link", { name: "Current second" });
  expect(screen.getAllByRole("listitem")).toHaveLength(2);
});

test("Back retains revealed pages, but session replacement forgets that person's expanded result", async () => {
  const replacement: Access = { role: "member", profile: "other", version: 0, printer_ids: null };
  const { user, runtime } = await open(path, {
    [OVERVIEW]: { body: overview },
    [SEARCH]: ({ query }) => ({
      body: new URLSearchParams(query).get("offset") === "1" ? page([card("next", "Next PLA")], 2, 1) : rows,
    }),
    "GET /api/filament/catalog/filaments/pla": { body: polyterra },
  });
  await user.click(await screen.findByRole("button", { name: "Show more" }));
  await screen.findByRole("link", { name: "Next PLA" });
  await user.click(screen.getByRole("link", { name: "PolyTerra PLA" }));
  await screen.findByRole("heading", { level: 1, name: "PolyTerra PLA" });
  window.history.back();
  await screen.findByRole("link", { name: "Next PLA" });
  runtime.setSession({ epoch: 100, access: replacement });
  await screen.findByRole("button", { name: "Show more" });
  expect(screen.queryByRole("link", { name: "Next PLA" })).toBeNull();
});
