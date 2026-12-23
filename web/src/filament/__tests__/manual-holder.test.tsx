import { expect, test } from "bun:test";
import { act, render as guest, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { render } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import { STREAM } from "../data/changes";
import type { PlaceCard } from "../data/places";
import { chip, place } from "./place-fixtures";

const black = chip("ABCDE", "Black");
const white = chip("FGHJK", "White");
const review = "5a56508b-2bc7-48ec-9120-e92f957516f1";
const former = place("PRE", "CoreOne L External", {
  kind: "external",
  columns: null,
  rows: null,
  label: "External",
  readings: [],
  spools: [black],
});
const current: PlaceCard = {
  ...former,
  code: "NEW",
  name: "Core One L External",
  attached: true,
  printer: { id: "local", name: "Core One L", model: "Prusa CORE One L", offline: false },
  placement_reviews: [{ position: null, token: review }],
  spools: [],
};
const sensed: PlaceCard = {
  ...current,
  code: "SNS",
  name: "Sensed External",
  printer: { id: "other", name: "Sensed", model: null, offline: false },
  readings: [
    {
      position: null,
      loaded: false,
      material: null,
      color: null,
      remaining: null,
      linked_code: null,
      seen_at: "2026-12-24T00:00:00Z",
    },
  ],
};
const path = "/api/filament/spools/ABCDE/place";
const places = "GET /api/filament/places";
const dialog = () => within(screen.getByRole("dialog"));

async function open(holders: PlaceCard[], mount = render) {
  window.history.replaceState(null, "", "/filament/places");
  const api = fakeApi({
    [places]: { body: { places: [former, ...holders], not_placed: [] } },
    "GET /api/filament/reusable-spools": { body: { reusable_spools: [] } },
  });
  const stream = api.stream(STREAM);
  mount(<FilamentApp />);
  const removed = within(await screen.findByRole("region", { name: former.name }));
  return { api, stream, removed, user: userEvent.setup() };
}

test("guests can see manual assignments but cannot move, assign or replace a spool", async () => {
  const { removed } = await open(
    [current, { ...current, code: "ALT", name: "Other External", spools: [white] }],
    guest,
  );
  expect(removed.getByRole("link", { name: /Black · ABCDE/ })).toBeTruthy();
  expect(removed.queryByRole("button", { name: /Move to printer/ })).toBeNull();
  expect(screen.getByText("No spool assigned")).toBeTruthy();
  expect(screen.getByRole("link", { name: /White · FGHJK/ })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Assign a spool|Change spool/ })).toBeNull();
});

test("recover a spool from a removed printer onto its current manual holder", async () => {
  const { api, user, removed } = await open([current, sensed]);
  expect(within(screen.getByRole("region", { name: current.name })).getByText("No spool assigned")).toBeTruthy();
  await user.click(removed.getByRole("button", { name: /Move.*printer/ }));
  expect(dialog().queryByText(sensed.name)).toBeNull();
  expect(dialog().queryByRole("button", { name: new RegExp(former.name) })).toBeNull();
  await user.click(dialog().getByRole("button", { name: /Core One L External/ }));
  expect(dialog().getByText("From CoreOne L External (former holder) to Core One L External.")).toBeTruthy();
  api.route(`PUT ${path}`, { body: {} });
  api.route(places, { body: { places: [{ ...current, spools: [black] }, sensed], not_placed: [] } });
  await user.click(dialog().getByRole("button", { name: "Move here" }));
  const active = within(screen.getByRole("region", { name: current.name }));
  expect(await active.findByRole("link", { name: /Black · ABCDE/ })).toBeTruthy();
  expect(screen.queryByRole("region", { name: former.name })).toBeNull();
  const [transfer] = api.sent("PUT", path);
  expect(transfer?.headers.get("X-Filament-Placement-Review")).toBe(review);
  expect(transfer?.body).toEqual({
    place: "NEW",
    expected: { place: "NEW", occupants: [], from_place: "PRE" },
  });
});

test("an occupied holder names the displaced spool and refuses a stale confirmation", async () => {
  const { api, user, removed, stream } = await open([{ ...current, spools: [white] }]);
  await user.click(removed.getByRole("button", { name: /Move.*printer/ }));
  await user.click(dialog().getByRole("button", { name: /Core One L External/ }));
  expect(dialog().getByText(/FGHJK to Holding/)).toBeTruthy();
  api.route(places, { body: { places: [former, current], not_placed: [white] } });
  await act(async () => stream.send("spools", {}));
  expect(await dialog().findByRole("alert")).toBeTruthy();
  expect(dialog().getByText("Move here").hasAttribute("disabled")).toBe(true);
  await user.click(dialog().getByText("Back"));
  await user.click(dialog().getByText("Cancel"));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(removed.getByRole("link", { name: /Black · ABCDE/ })).toBeTruthy();
});

test("a removed holder is not offered as a new destination and never takes over a reporting printer", async () => {
  const { removed } = await open([sensed]);
  expect(removed.queryByRole("button", { name: /Move.*printer/ })).toBeNull();
  expect(removed.getByRole("link", { name: /Black · ABCDE/ })).toBeTruthy();
});

test("a manual holder also lets you replace its spool directly from Places", async () => {
  const { user } = await open([{ ...current, spools: [white] }]);
  const holder = within(screen.getByRole("region", { name: current.name }));
  await user.click(holder.getByRole("button", { name: "Change spool" }));
  await user.click(dialog().getByRole("button", { name: /Black · ABCDE/ }));
  expect(dialog().getByText(/FGHJK to Holding/)).toBeTruthy();
});
