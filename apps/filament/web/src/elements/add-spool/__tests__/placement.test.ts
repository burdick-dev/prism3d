import { expect, test } from "bun:test";
import { screen, within } from "../../../__tests__/fixture";
import type { UntaggedSpool } from "../../../data/rfid-tags";
import { addPath, matchedSlot, mountAdd, slotParams, slotPath, slotReview, slotTag, untaggedPath } from "./fixture";

const search = `?${slotParams}`;
const events = "/api/filament/events";
const stale = { code: "stale_placement_review", error: "Choose again." };

test.each([undefined, null, 17, "2026-12-24T00:00:00Z"])(
  "an add cannot use a missing or invalid slot proof (%s)",
  async (proof) => {
    const { api, user } = await mountAdd(search, {
      [`GET ${slotPath}`]: { body: { ...matchedSlot, placement_review: proof } },
    });
    await user.click(await screen.findByRole("button", { name: "Save" }));
    expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe(stale.code);
    expect(screen.getByRole("button", { name: "Save" })).toHaveProperty("disabled", true);
    expect(api.sent("POST", addPath)).toEqual([]);
  },
);

test("a refreshing slot cannot substitute a different proof for an open Add draft", async () => {
  const { api, user } = await mountAdd(
    search,
    {
      [`GET ${slotPath}`]: { body: { ...matchedSlot, placed: { code: "J2J2J" } } },
      [`POST ${addPath}`]: { status: 409, body: stale },
    },
    {
      beforeMount: (api) => {
        api.stream(events);
      },
    },
  );
  const save = await screen.findByRole("button", { name: "Save" });
  const refreshed = Promise.withResolvers<void>();
  api.route(`GET ${slotPath}`, () => {
    refreshed.resolve();
    return {
      body: {
        ...matchedSlot,
        place: { code: "N3W", name: "Another AMS", position: 3 },
        placed: { code: "F4F4F" },
        placement_review: "3754644f-d650-4ccd-9664-817008d4815d",
      },
    };
  });
  api.stream(events).send("places", {});
  await refreshed.promise;
  await user.click(save);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe(stale.code);
  expect(screen.getByRole("textbox", { name: "Place" })).toHaveProperty("value", "H2D Workshop A › Position 3");
  expect(save).toHaveProperty("disabled", true);
  expect(window.location.pathname).toBe("/filament/spools/new");
  expect(api.sent("POST", addPath).map(({ headers }) => headers.get("X-Filament-Placement-Review"))).toEqual([
    slotReview,
  ]);
});

test("a stale RFID link from Add does not offer another write from the same slot review", async () => {
  const code = "G7QXA";
  const existing: UntaggedSpool = {
    code,
    name: "Charcoal Black",
    remaining_grams: 670,
    color_id: "polyterra-black",
    place: "Shelf A",
  };
  const linkPath = `/api/filament/spools/${code}/rfid-tag`;
  const { api, user } = await mountAdd(search, {
    [`GET ${untaggedPath}`]: { body: { spools: [existing] } },
    [`POST ${linkPath}`]: { status: 409, body: stale },
  });
  const dialog = within(await screen.findByRole("dialog", { name: "Which of your spools is this?" }));
  const pick = dialog.getByRole("button", { name: `This one, spool ${code}` });
  await user.click(pick);
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe(stale.code);
  expect(pick).toHaveProperty("disabled", true);
  expect(dialog.getByRole("button", { name: "Add as a new spool" })).toHaveProperty("disabled", true);
  expect(api.sent("POST", linkPath).map(({ headers }) => headers.get("X-Filament-Placement-Review"))).toEqual([
    slotReview,
  ]);
  expect(api.sent("POST", addPath)).toEqual([]);
});

test("picking a malformed tag review for a manual add leaves the draft untagged", async () => {
  const slot = {
    printer: "printer-1",
    unit_id: 0,
    slot: 3,
    holder: null,
    kind: "bambu_rfid",
    value: slotTag,
    place: "Workshop A",
    position: 3,
    filament: null,
    brand: null,
    placement_review: { token: slotReview },
  };
  const { api, user } = await mountAdd(undefined, {
    "GET /api/filament/rfid-tags/unlinked": { body: { slots: [slot] } },
  });
  await user.click(await screen.findByRole("button", { name: "Use a tag from an AMS…" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Link an RFID tag" }));
  await user.click(await dialog.findByRole("button", { name: "Link Workshop A · Position 3" }));
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe(stale.code);
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(screen.getByRole("textbox", { name: "RFID tag" })).toHaveProperty("value", "None");
  expect(api.sent("POST", addPath)).toEqual([]);
});
