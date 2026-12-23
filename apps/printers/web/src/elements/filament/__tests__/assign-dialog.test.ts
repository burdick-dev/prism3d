import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import {
  ams,
  clean,
  fixture,
  holder,
  lookup,
  matched,
  openTile,
  place,
  placementReview,
  printer,
  sea,
  shownSpool,
  slot,
} from "./fixture";

afterEach(clean);

const list = "GET /api/filament/spools";
const put = "PUT /api/filament/spools/YEL01/place";
const assigned = { ...sea, code: "YEL01", color_name: "Yellow", hex: "#F5F020" };

const listed = (code: string, name: string, hex: string, material = "PLA", kind = "shelf", remaining_grams = 800) => ({
  filament: { brand: "Bambu Lab", name, material },
  spools: [{ code, color: { name: "Color", hex, hexes: [] }, place: { kind }, remaining_grams }],
});
const groups = [
  listed("YEL01", "PLA Basic", "#F5F020"),
  listed("BLU01", "PLA Basic", "#1F4FBF"),
  listed("PET01", "PETG HF", "#F8F81C", "PETG"),
  listed("AMS01", "PLA Basic", "#F5F020", "PLA", "ams"),
  listed("EXT01", "PLA Basic", "#F5F020", "PLA", "external"),
  listed("USED1", "PLA Basic", "#F5F020", "PLA", "shelf", 0),
];

async function open(options: Parameters<typeof fixture>[0] = {}, external = false) {
  const api = fixture({
    ...options,
    routes: {
      [lookup]: () => (external ? matched(null) : matched(null, place)),
      [list]: () => Response.json({ groups }),
      [put]: () => Response.json({}),
      ...options.routes,
    },
  });
  api.mount(printer(external ? { slots: [holder] } : { slots: [slot], details: ams }));
  const tile = await openTile(external ? /No spool assigned/ : /PLA/);
  fireEvent.click(await screen.findByRole("button", { name: "Assign a spool…" }));
  const dialog = await screen.findByRole("dialog", { name: /Assign a spool to/ });
  return { api, tile, dialog, picker: within(dialog) };
}

test("starts with eligible material and color matches and searches remaining stock across fields", async () => {
  const { picker } = await open();
  const codes = () => picker.queryAllByRole<HTMLInputElement>("radio").map(({ value }) => value);
  await picker.findByRole("radio");
  expect(codes()).toEqual(["YEL01"]);

  fireEvent.click(picker.getByRole("checkbox", { name: "Only PLA in a close color" }));
  await waitFor(() => expect(codes()).toHaveLength(3));
  const search = picker.getByRole("searchbox", { name: "Search your spools" });
  fireEvent.input(search, { target: { value: "petg bambu" } });
  await waitFor(() => expect(codes()).toEqual(["PET01"]));
});

test("matches stock by the catalog name and labels unnamed stock with its code and rounded weight", async () => {
  const { picker } = await open({
    routes: {
      [list]: () =>
        Response.json({
          groups: [
            ...groups,
            { filament: null, spools: [{ code: "ODD01", color: null, place: null, remaining_grams: 120.4 }] },
          ],
        }),
    },
  });
  const named = await picker.findByRole("radio", { name: "Bambu Lab PLA Basic Color YEL01 · 800 g" });
  expect(named).toHaveProperty("value", "YEL01");
  expect(picker.queryByRole("radio", { name: /ODD01/ })).toBeNull();
  fireEvent.click(picker.getByRole("checkbox"));
  expect(await picker.findByRole("radio", { name: "Spool ODD01 · 120 g" })).toHaveProperty("value", "ODD01");
});

test("writes the chosen spool to its position, then updates details and focuses the slot without events", async () => {
  const { api, tile, picker } = await open();
  const submit = picker.getByRole("button", { name: "Assign" });
  expect(submit).toHaveProperty("disabled", true);
  fireEvent.click(await picker.findByRole("radio"));
  await waitFor(() => expect(submit).toHaveProperty("disabled", false));
  api.route(lookup, () => matched(assigned, place));
  fireEvent.click(submit);

  await waitFor(() => expect(screen.queryByRole("dialog") === null).toBe(true));
  expect(JSON.parse(String(api.sent(put)[0]?.init.body))).toEqual({ place: "place-a", position: 3 });
  expect(new Headers(api.sent(put)[0]?.init.headers).get("X-Filament-Placement-Review")).toBe(placementReview);
  expect(document.activeElement === tile).toBe(true);
  expect(tile.getAttribute("aria-expanded")).toBe("true");
  await waitFor(async () => expect((await shownSpool())?.getAttribute("spool-code")).toBe("YEL01"));
  expect(screen.getByRole("button", { name: "Assign a different spool" }).tagName).toBe("BUTTON");
});

test("an external holder assignment omits position and refreshes its tile and open details", async () => {
  const { api, picker } = await open({}, true);
  expect(picker.getByText("No spool assigned.").tagName).toBe("P");
  fireEvent.click(await picker.findByRole("radio", { name: /YEL01/ }));
  api.route(lookup, () => matched(assigned));
  const submit = picker.getByRole("button", { name: "Assign" });
  await waitFor(() => expect(submit).toHaveProperty("disabled", false));
  fireEvent.click(submit);
  const tile = await screen.findByRole("button", { name: /Yellow.*PLA.*YEL01/ });
  expect(JSON.parse(String(api.sent(put)[0]?.init.body))).toEqual({ place: "place-e" });
  expect(new Headers(api.sent(put)[0]?.init.headers).get("X-Filament-Placement-Review")).toBe(placementReview);
  expect(document.activeElement).toBe(tile);
  await waitFor(async () => expect((await shownSpool())?.getAttribute("spool-code")).toBe("YEL01"));
});

test("refused or failed writes stay in the picker and show the refusal or a safe fallback", async () => {
  const { api, picker } = await open({
    routes: { [put]: () => Response.json({ error: "That spool is in use." }, { status: 409 }) },
  });
  const submit = picker.getByRole("button", { name: "Assign" });
  fireEvent.click(await picker.findByRole("radio"));
  await waitFor(() => expect(submit).toHaveProperty("disabled", false));
  fireEvent.click(submit);
  expect((await picker.findByRole("alert")).textContent).toBe("That spool is in use.");
  expect(submit).toHaveProperty("disabled", false);
  api.route(put, () => {
    throw new TypeError("offline");
  });
  fireEvent.click(submit);
  await waitFor(() => expect(picker.getByRole("alert").textContent).toBe("The spool could not be assigned."));
});

test("unavailable candidate stock can be retried, and an empty match is distinct", async () => {
  const { api, picker } = await open({ routes: { [list]: () => new Response(null, { status: 500 }) } });
  const failure = within(await picker.findByRole("alert"));
  expect(picker.queryByRole("group", { name: "Your spools" })).toBeNull();
  expect(picker.getByRole("button", { name: "Assign" })).toHaveProperty("disabled", true);
  api.route(list, () => Response.json({ groups: [listed("BLU01", "PLA Basic", "#1F4FBF")] }));
  fireEvent.click(failure.getByRole("button", { name: "Try again" }));
  expect((await picker.findByText(/None of your spools match/)).tagName).toBe("P");
  expect(picker.queryByRole("alert")).toBeNull();
});

test.each([null, "malformed"])(
  "never writes a slot assignment without valid placement evidence: %s",
  async (review) => {
    const { api, picker } = await open({ routes: { [lookup]: () => matched(null, place, review) } });
    const submit = picker.getByRole("button", { name: "Assign" });
    fireEvent.click(await picker.findByRole("radio"));
    await waitFor(() => expect(submit).toHaveProperty("disabled", false));
    fireEvent.click(submit);
    expect((await picker.findByText(/Close and open the editor again/)).getAttribute("role")).toBe("alert");
    expect(submit).toHaveProperty("disabled", true);
    expect(api.sent(put)).toEqual([]);
  },
);

test("a stale assignment refreshes the slot but only a new review may use the new proof", async () => {
  const { api, picker, tile } = await open({
    routes: {
      [put]: () => Response.json({ code: "stale_placement_review", error: "Review the slot again." }, { status: 409 }),
    },
  });
  const newer = "d09bd13e-86ae-4a50-a8f4-8833cb47b189";
  api.route(lookup, () => matched(null, place, newer));
  async function submitIn(dialog: typeof picker) {
    const submit = dialog.getByRole("button", { name: "Assign" });
    fireEvent.click(await dialog.findByRole("radio"));
    await waitFor(() => expect(submit).toHaveProperty("disabled", false));
    fireEvent.click(submit);
    return submit;
  }
  const submit = await submitIn(picker);
  expect((await picker.findByRole("alert")).textContent).toBe("Review the slot again.");
  expect(submit).toHaveProperty("disabled", true);
  expect(api.sent(put)).toHaveLength(1);
  await waitFor(() => expect(api.sent(lookup).length).toBeGreaterThan(1));
  fireEvent.click(picker.getByRole("button", { name: "Cancel" }));
  if (tile.getAttribute("aria-expanded") !== "true") fireEvent.click(tile);
  fireEvent.click(await screen.findByRole("button", { name: "Assign a spool…" }));
  api.route(put, () => Response.json({}));
  await submitIn(within(await screen.findByRole("dialog")));
  await waitFor(() => expect(api.sent(put)).toHaveLength(2));
  expect(api.sent(put).map(({ init }) => new Headers(init.headers).get("X-Filament-Placement-Review"))).toEqual([
    placementReview,
    newer,
  ]);
});

test("only assigns a spool the picker still shows after changes to search or the filter", async () => {
  const { api, picker } = await open();
  const submit = picker.getByRole("button", { name: "Assign" });
  fireEvent.click(await picker.findByRole("radio"));
  await waitFor(() => expect(submit).toHaveProperty("disabled", false));
  const search = picker.getByRole("searchbox", { name: "Search your spools" });
  fireEvent.input(search, { target: { value: "zzz" } });
  await waitFor(() => expect(submit).toHaveProperty("disabled", true));
  fireEvent.input(search, { target: { value: "" } });
  fireEvent.click(picker.getByRole("checkbox"));
  fireEvent.input(search, { target: { value: "petg" } });
  await waitFor(() => expect(picker.getByRole("radio", { name: /PET01/ })).toHaveProperty("checked", false));
  expect(submit).toHaveProperty("disabled", true);
  expect(api.sent(put)).toEqual([]);
});

test("a drag from inside does not dismiss; Escape and pressing the backdrop return focus without a write", async () => {
  const { api, dialog, picker, tile } = await open();
  fireEvent.mouseDown(await picker.findByRole("radio"));
  fireEvent.mouseUp(dialog);
  fireEvent.click(dialog);
  expect(screen.getByRole("dialog")).toBe(dialog);
  fireEvent(dialog, new Event("cancel", { cancelable: true }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(document.activeElement).toBe(tile);
  fireEvent.click(await screen.findByRole("button", { name: "Assign a spool…" }));
  fireEvent.mouseDown(await screen.findByRole("dialog"));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(document.activeElement).toBe(tile);
  expect(api.sent(put)).toEqual([]);
});

test("an assignment that finishes after Cancel still updates the underlying slot", async () => {
  const pending = Promise.withResolvers<Response>();
  const { api, picker } = await open({ routes: { [put]: () => pending.promise } });
  fireEvent.click(await picker.findByRole("radio"));
  const submit = picker.getByRole("button", { name: "Assign" });
  await waitFor(() => expect(submit).toHaveProperty("disabled", false));
  fireEvent.click(submit);
  await waitFor(() => expect(api.sent(put)).toHaveLength(1));
  fireEvent.click(picker.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  api.route(lookup, () => matched(assigned, place));
  pending.resolve(Response.json({}));
  await waitFor(async () => expect((await shownSpool())?.getAttribute("spool-code")).toBe("YEL01"));
});
