import { afterEach, expect, test } from "bun:test";
import { fireEvent } from "@testing-library/dom";
import type { fakeApi } from "../../../__tests__/fixture";
import type { SpoolPrint } from "../../../data/prints";
import {
  archived,
  at,
  click,
  code,
  detail,
  path,
  remaining,
  replacement,
  screen,
  spool,
  waitFor,
  within,
} from "./fixture";

afterEach(() => {
  document.body.replaceChildren();
});

test("opens a lowercase spool code and shows the identified stock and purchase records", async () => {
  const { element } = await detail(spool, {}, { attributes: { "record-id": code.toLowerCase() } });
  await screen.findByRole("heading", { level: 1, name: "Aqua Blue" });
  expect(screen.getByLabelText("Spool code").getAttribute("value")).toBe(code);
  await waitFor(() => expect(remaining()).toBe("640"));
  expect(screen.getByRole("region", { name: "Where it is" })).toBeInstanceOf(HTMLElement);
  expect(screen.getByRole("region", { name: "Purchase details" })).toBeInstanceOf(HTMLElement);
  expect(element.shadowRoot).toBeNull();
});

test("a spool opened from Printers links back to Printers", async () => {
  await detail(spool, {}, { attributes: { search: "?from=printers" } });
  expect((await screen.findByRole("link", { name: "← Printers" })).getAttribute("href")).toBe("/");
});

test("an unknown code is not found", async () => {
  await detail(spool, { [`GET ${path}`]: { status: 404 } });
  await screen.findByRole("heading", { name: "Spool not found" });
  expect(screen.queryByRole("region", { name: "Weight" })).toBeNull();
});

test("guests can see weight without purchase, tags, or write controls", async () => {
  await detail(spool, {}, { access: { role: "guest" } });
  await screen.findByRole("region", { name: "Weight" });
  expect(screen.queryByRole("button", { name: "Update weight" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Move" })).toBeNull();
  expect(screen.queryByRole("region", { name: "Purchase details" })).toBeNull();
  expect(screen.queryByRole("region", { name: "Tags" })).toBeNull();
});

test("an on-order spool can be received but cannot be weighed, moved or dried", async () => {
  await detail({ ...spool, on_order: true, place: null });
  const ordered = within(await screen.findByRole("region", { name: "On order" }));
  expect(ordered.getByRole("link", { name: "Receive" }).getAttribute("href")).toBe(`/filament/receive?spools=${code}`);
  for (const name of ["Weight", "Where it is", "Drying", "Tags"])
    expect(screen.queryByRole("region", { name })).toBeNull();
});

test("an in-stock spool has no On order banner", async () => {
  await detail();
  await screen.findByRole("region", { name: "Weight" });
  expect(screen.queryByRole("region", { name: "On order" })).toBeNull();
});

test("removed spools offer Restore instead of stock actions", async () => {
  await detail({ ...archived, removed_at: at });
  const removed = within(await screen.findByRole("region", { name: "Removed" }));
  expect(removed.getByRole("button", { name: "Restore" })).toBeInstanceOf(HTMLButtonElement);
  for (const name of [/More/, "Move", "Update weight"]) expect(screen.queryByRole("button", { name })).toBeNull();
});

test("a late answer for the old record never replaces the new spool", async () => {
  const slow = Promise.withResolvers<{ body: typeof spool }>();
  const { element } = await detail(spool, {
    [`GET ${path}`]: () => slow.promise,
    [`GET /api/filament/spools/${replacement}`]: {
      body: {
        ...spool,
        code: replacement,
        color: { ...spool.color, id: "red", name: "Red", hex: "990000", hexes: [], transmission_distance: null },
      },
    },
  });
  await screen.findByRole("status", { name: "Loading spool" });
  element.setAttribute("record-id", replacement);
  await screen.findByRole("heading", { level: 1, name: "Red" });
  slow.resolve({ body: spool });
  expect(screen.queryByRole("heading", { level: 1, name: "Aqua Blue" })).toBeNull();
});

test("a later read failure warns above kept stock and retry recovers", async () => {
  let change: ReturnType<ReturnType<typeof fakeApi>["stream"]> | undefined;
  const { api } = await detail(
    spool,
    {},
    {
      beforeMount: (server) => {
        change = server.stream("/api/filament/events");
      },
    },
  );
  await waitFor(() => expect(remaining()).toBe("640"));
  api.route(`GET ${path}`, { status: 503 });
  change?.send("spools", { ids: [code] });
  await screen.findByRole("alert", { name: "Spool detail may be out of date" });
  expect(remaining()).toBe("640");
  api.route(`GET ${path}`, { body: { ...spool, remaining_grams: 520 } });
  await click("Retry spool detail");
  await waitFor(() => expect(remaining()).toBe("520"));
  expect(screen.queryByRole("alert", { name: "Spool detail may be out of date" })).toBeNull();
});

test("lost access clears the open editor and the old record", async () => {
  const { runtime } = await detail();
  await click(/More/);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Edit purchase" }));
  await screen.findByRole("dialog");
  runtime.setSession(null);
  await screen.findByRole("status", { name: "Spool access required" });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByLabelText("Remaining weight")).toBeNull();
});

const print = (job: string, state: SpoolPrint["state"], grams: number | null): SpoolPrint => ({
  job_id: job,
  name: job,
  printer: "Workshop",
  at,
  state,
  grams,
  progress: 0.4,
});

test("prints count measurement while printing and after each end", async () => {
  await detail({
    ...spool,
    prints: [
      print("Fixture A", "printing", 42),
      print("Fixture B", "failed", 96),
      print("Fixture C", "stopped", 118),
      print("Fixture D", "finished", 120),
    ],
  });
  const recent = within(await screen.findByRole("region", { name: "Recent prints" }));
  expect(recent.getAllByRole("listitem")).toHaveLength(4);
  expect(recent.getByText("42 g so far")).toBeInstanceOf(HTMLElement);
  expect(recent.getByText("118 g")).toBeInstanceOf(HTMLElement);
});

test("on a phone the last three prints are shown, with unmeasured prints distinguished", async () => {
  await detail(
    {
      ...spool,
      prints: [
        print("Fixture A", "printing", null),
        print("Fixture B", "failed", null),
        print("Fixture C", "finished", 120),
        print("Fixture D", "finished", 0),
      ],
    },
    {},
    { narrow: true },
  );
  const recent = within(await screen.findByRole("region", { name: "Recent prints" }));
  expect(recent.getAllByRole("listitem")).toHaveLength(3);
  expect(recent.getByText("Not measured")).toBeInstanceOf(HTMLElement);
  expect(recent.queryByText("Fixture D")).toBeNull();
});

test("no prints means no Recent prints section", async () => {
  await detail();
  await screen.findByRole("region", { name: "Weight" });
  expect(screen.queryByRole("region", { name: "Recent prints" })).toBeNull();
});
