import { expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import { html, render } from "lit";
import { open as openInventory } from "../../__tests__/fixture";
import type { PlaceCard, Places, Reported } from "../../data/places";
import "../assign-spool";
import { AMS, chip, DRYER, h2d, holderReview, LEFT, place, places, secondReview, thirdReview } from "./answers";
import { dialog, mountPlaces, path, region, streamPath, usePlaceFixture } from "./fixture";

usePlaceFixture();

const code = "K2BWN";
const spool = chip(code, "Jade White");
const report = { position: 2, filament: "PLA Support" };
const tag = { kind: "bambu_rfid", value: "AABB", printer: h2d.id, unit_id: 0, slot: 2 };
const move = `/api/filament/spools/${code}/place`;
const rfid = `/api/filament/spools/${code}/rfid-tag`;
const buttons = (name: string | RegExp) =>
  waitFor(() => {
    const active = screen.queryByRole("dialog");
    const button = active && within(active).queryByRole<HTMLButtonElement>("button", { name });
    if (!button) throw new Error(`No dialog action for ${name}`);
    return button;
  });
const press = async (name: string | RegExp) => fireEvent.click(await buttons(name));
const position2 = "H2D Workshop A, position 2";

async function open(reported: Reported[] = []) {
  const answer: Places = {
    places: places.places.map((item) => (item.code === AMS ? { ...item, reported } : item)),
    not_placed: [spool, chip("F2JWN", "Moss", { has_rfid: true })],
  };
  const { api } = await mountPlaces(
    { [`GET ${path}`]: { body: answer } },
    {
      beforeMount: (api) => {
        api.stream(streamPath);
      },
    },
  );
  await screen.findByRole("region", { name: "H2D Workshop A" });
  function saved(destination: string, position: number | null) {
    api.route(`GET ${path}`, {
      body: {
        places: answer.places.map((item) =>
          item.code === destination ? { ...item, reported: [], spools: [{ ...spool, position }] } : item,
        ),
        not_placed: [],
      },
    });
    api.route(`PUT ${move}`, { body: {} });
    api.route(`POST ${rfid}`, { body: {} });
  }
  return { answer, api, saved, stream: api.stream(streamPath) };
}

async function mismatch() {
  fireEvent.click(screen.getByRole("button", { name: "Reported PLA Support here" }));
  await screen.findByRole("dialog");
}

test("a standalone assignment picker cannot offer stock until its own read succeeds", async () => {
  const awaiting = Promise.withResolvers<{ status: number }>();
  const { api } = await openInventory("/filament/unknown", { [`GET ${path}`]: () => awaiting.promise });
  const dryer = place("DR5", "Example dryer", { kind: "dryer" });
  const outlet = document.createElement("div");
  document.body.append(outlet);
  render(html`<filament-assign-spool .target=${{ place: dryer, position: null }}></filament-assign-spool>`, outlet);
  const picker = within(await screen.findByRole("dialog"));
  expect((await picker.findByRole("status")).tagName).toBe("P");
  awaiting.resolve({ status: 503 });
  expect((await picker.findByRole("alert")).tagName).toBe("P");
  expect(picker.getByRole("button", { name: "Cancel" }).tagName).toBe("BUTTON");
  expect(picker.queryByRole("searchbox")).toBeNull();
  expect(api.sent("PUT", move)).toEqual([]);
});

test("searching stock and confirming an empty AMS position writes the exact spot", async () => {
  const { api, saved } = await open();
  const target = "H2D Workshop A, position 3";
  fireEvent.click(region(target).getByRole("button", { name: `Assign a spool to ${target}` }));
  await screen.findByRole("dialog");
  const search = await dialog().findByRole<HTMLInputElement>("searchbox", { name: "Find a spool" });
  fireEvent.input(search, { target: { value: "jade holding" } });
  await waitFor(() => expect(dialog().queryByRole("button", { name: /E5NHT/ }) === null).toBe(true));
  fireEvent.input(search, { target: { value: "no matching color" } });
  await waitFor(() => expect(dialog().queryByRole("button", { name: /K2BWN/ }) === null).toBe(true));
  fireEvent.input(search, { target: { value: "k2bwn" } });
  await press(/K2BWN/);
  await press("Back");
  expect((await screen.findByRole<HTMLInputElement>("searchbox", { name: "Find a spool" })).value).toBe("k2bwn");
  await press(/K2BWN/);
  saved(AMS, 3);
  await press("Move here");
  expect((await region(target).findByRole("link", { name: /K2BWN/ })).getAttribute("href")).toBe(
    "/filament/spools/K2BWN",
  );
  const [request] = api.sent("PUT", move);
  expect(request?.headers.get("X-Filament-Placement-Review")).toBe(thirdReview);
  expect(request?.body).toEqual({ place: AMS, position: 3, expected: { place: AMS, occupants: [] } });
});

test("a mismatch excludes the occupant and a refused replacement can be retried", async () => {
  const { api, saved } = await open([report]);
  await mismatch();
  await buttons(/K2BWN/);
  expect(dialog().queryByRole("button", { name: /K7Q2M/ })).toBeNull();
  await press(/K2BWN/);
  api.route(`PUT ${move}`, { status: 409, body: { error: "Spool unavailable." } });
  await press("Move here");
  await dialog().findByRole("alert");
  expect(region(position2).getByRole("link", { name: /K7Q2M/ }).getAttribute("href")).toBe("/filament/spools/K7Q2M");
  saved(AMS, 2);
  await press("Move here");
  expect((await region(position2).findByRole("link", { name: /K2BWN/ })).getAttribute("href")).toBe(
    "/filament/spools/K2BWN",
  );
});

test.each([true, false])("an unclaimed RFID tag requires a separate opt-in (selected=%s)", async (select) => {
  const { api, saved } = await open([{ ...report, rfid_tag: tag }]);
  await mismatch();
  await buttons(/K2BWN/);
  expect(dialog().queryByRole("button", { name: /F2JWN/ })).toBeNull();
  await press(/K2BWN/);
  const check = await screen.findByRole<HTMLInputElement>("checkbox", { name: /Also link the RFID tag/ });
  expect(check.checked).toBe(false);
  if (select) check.click();
  saved(AMS, 2);
  await press("Move here");
  expect((await region(position2).findByRole("link", { name: /K2BWN/ })).getAttribute("href")).toBe(
    "/filament/spools/K2BWN",
  );
  if (select) {
    const [request] = api.sent("POST", rfid);
    expect(request?.headers.get("X-Filament-Placement-Review")).toBe(secondReview);
    expect(request?.body).toEqual({ ...tag, expected: { place: AMS, occupants: ["K7Q2M"] } });
    expect(api.sent("PUT", move)).toEqual([]);
  } else {
    expect(api.sent("PUT", move)[0]?.body).toEqual({
      place: AMS,
      position: 2,
      expected: { place: AMS, occupants: ["K7Q2M"] },
    });
    expect(api.sent("POST", rfid)).toEqual([]);
  }
});

test("an existing occupant can be identified explicitly without moving it", async () => {
  const { api } = await open([{ ...report, rfid_tag: tag }]);
  await mismatch();
  await press(/K7Q2M/);
  const link = await buttons("Link RFID tag");
  expect(link.disabled).toBe(true);
  dialog().getByRole<HTMLInputElement>("checkbox").click();
  await waitFor(() => expect(link.disabled).toBe(false));
  api.route("POST /api/filament/spools/K7Q2M/rfid-tag", { body: {} });
  api.route(`GET ${path}`, { body: places });
  fireEvent.click(link);
  await waitFor(() => expect(screen.queryByRole("dialog") === null).toBe(true));
  expect(region(position2).getByRole("link", { name: /K7Q2M/ }).getAttribute("href")).toBe("/filament/spools/K7Q2M");
  expect(api.sent("PUT", "/api/filament/spools/K7Q2M/place")).toEqual([]);
});

test("a changed report blocks moving into an unconfirmed placement", async () => {
  const { api, stream, saved } = await open([report]);
  await mismatch();
  await press(/F2JWN/);
  await buttons("Move here");
  saved(AMS, 2);
  stream.send("places", {});
  expect((await dialog().findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect((await buttons("Move here")).disabled).toBe(true);
  expect(api.sent("PUT", move)).toEqual([]);
});

const position3 = "H2D Workshop A, position 3";

async function confirmThird() {
  fireEvent.click(region(position3).getByRole("button", { name: `Assign a spool to ${position3}` }));
  await press(/K2BWN/);
  await buttons("Move here");
}

function withThird(answer: Places, update: Partial<PlaceCard>): Places {
  return {
    ...answer,
    places: answer.places.map((place) => (place.code === AMS ? { ...place, ...update } : place)),
  };
}

test.each([
  { case: "another position", reviews: [{ position: 2, token: secondReview }] },
  { case: "an absent list", reviews: undefined },
  { case: "an invalid token", reviews: [null, 3, { position: 3, token: "2026-12-24T00:00:00Z" }] },
  { case: "an ambiguous position", reviews: [{ position: 3 }, { position: 3, token: thirdReview }] },
])("$case cannot authorize a printer placement", async ({ reviews }) => {
  const answer = withThird(places, { placement_reviews: reviews });
  const { api } = await mountPlaces({ [`GET ${path}`]: { body: { ...answer, not_placed: [spool] } } });
  await screen.findByRole("region", { name: position3 });
  await confirmThird();
  await press("Move here");
  expect((await dialog().findByRole("alert")).getAttribute("data-error")).toBe("stale_placement_review");
  expect((await buttons("Move here")).disabled).toBe(true);
  expect(api.sent("PUT", move)).toEqual([]);
});

const changedIdentities: { case: string; change: Partial<PlaceCard> }[] = [
  { case: "printer identity", change: { printer: { ...h2d, id: "replacement-machine" } } },
  {
    case: "occupant identity with the same displayed code",
    change: { spools: [chip("K7Q2M", "Aqua Blue", { position: 2, id: "replacement-spool" })] },
  },
];

test.each(changedIdentities)("changing $case blocks the open confirmation", async ({ change }) => {
  const { answer, api, stream } = await open([report]);
  await mismatch();
  await press(/K2BWN/);
  await buttons("Move here");
  api.route(`GET ${path}`, { body: withThird(answer, change) });
  stream.send("places", {});
  expect((await dialog().findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect((await buttons("Move here")).disabled).toBe(true);
  expect(api.sent("PUT", move)).toEqual([]);
});

test("a stale placement writes the reviewed proof once and requires reopening for the fresh proof", async () => {
  const { answer, api, saved, stream } = await open();
  await confirmThird();
  const renewed = "e4a8b288-54c2-4162-843b-ca8fbfc41928";
  const refreshed = withThird(answer, { placement_reviews: [{ position: 3, token: renewed }] });
  api.route(`GET ${path}`, {
    body: {
      ...refreshed,
      places: refreshed.places.map((place) =>
        place.code === AMS ? place : { ...place, name: `Latest ${place.name}` },
      ),
    },
  });
  stream.send("places", {});
  await screen.findByRole("region", { name: "Latest Shelf A" });
  api.route(`PUT ${move}`, { status: 409, body: { code: "stale_placement_review", error: "Choose again." } });
  await press("Move here");
  expect((await dialog().findByRole("alert")).getAttribute("data-error")).toBe("stale_placement_review");
  await press("Back");
  await press(/K2BWN/);
  expect((await buttons("Move here")).disabled).toBe(true);
  expect(api.sent("PUT", move).map(({ headers }) => headers.get("X-Filament-Placement-Review"))).toEqual([thirdReview]);
  await press("Back");
  await press("Cancel");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await confirmThird();
  saved(AMS, 3);
  await press("Move here");
  expect((await region(position3).findByRole("link", { name: /K2BWN/ })).getAttribute("href")).toBe(
    "/filament/spools/K2BWN",
  );
  expect(api.sent("PUT", move).map(({ headers }) => headers.get("X-Filament-Placement-Review"))).toEqual([
    thirdReview,
    renewed,
  ]);
});

test.each([
  ["Sunlu dryer", DRYER],
  ["H2D Workshop External left", LEFT],
] as const)("%s can cancel or confirm assignment without an AMS position", async (name, destination) => {
  const { api, saved } = await open();
  const add = region(name).getByRole("button", { name: /Assign a spool|Add a spool/ });
  fireEvent.click(add);
  await screen.findByRole("dialog");
  await press("Cancel");
  await waitFor(() => expect(screen.queryByRole("dialog") === null).toBe(true));
  expect(api.sent("PUT", move)).toEqual([]);
  fireEvent.click(add);
  await screen.findByRole("dialog");
  await press(/K2BWN/);
  saved(destination, null);
  await press("Move here");
  expect((await region(name).findByRole("link", { name: /K2BWN/ })).getAttribute("href")).toBe(
    "/filament/spools/K2BWN",
  );
  const [request] = api.sent("PUT", move);
  expect(request?.headers.get("X-Filament-Placement-Review")).toBe(destination === LEFT ? holderReview : null);
  expect(request?.body).toEqual(
    destination === LEFT ? { place: LEFT, expected: { place: LEFT, occupants: [] } } : { place: destination },
  );
});

const black = chip("ABCDE", "Black");
const white = chip("FGHJK", "White");
const former = place("PRE", "Former external", {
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
  name: "Manual external",
  attached: true,
  spools: [],
  printer: { id: "fixture-printer", name: "Manual printer", model: "Manual", offline: false },
  placement_reviews: [{ position: null, token: holderReview }],
};
const sensed: PlaceCard = {
  ...current,
  code: "SNS",
  name: "Reporting external",
  printer: { id: "fixture-sensed", name: "Reporting printer", model: null, offline: false },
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
const recover = "/api/filament/spools/ABCDE/place";

async function holders(extra: PlaceCard[], guest = false) {
  const { api } = await mountPlaces(
    { [`GET ${path}`]: { body: { places: [former, ...extra], not_placed: [] } } },
    {
      beforeMount: (api) => {
        api.stream(streamPath);
      },
      ...(guest ? { access: { role: "guest" } } : {}),
    },
  );
  await screen.findByRole("region", { name: former.name });
  return { api, stream: api.stream(streamPath) };
}

test("guests can see manual assignments but cannot move or replace them", async () => {
  await holders([current, { ...current, code: "ALT", name: "Other External", spools: [white] }], true);
  expect(region(former.name).getByRole("link", { name: /ABCDE/ }).getAttribute("href")).toBe("/filament/spools/ABCDE");
  expect(screen.getByRole("link", { name: /FGHJK/ }).getAttribute("href")).toBe("/filament/spools/FGHJK");
  expect(screen.queryByRole("button", { name: /Move to printer|Assign a spool|Change spool/ })).toBeNull();
});

async function chooseManualHolder() {
  fireEvent.click(region(former.name).getByRole("button", { name: /Move to printer/ }));
  await screen.findByRole("dialog");
  await buttons(/Manual external/);
  expect(dialog().queryByRole("button", { name: /Former external|Reporting external/ })).toBeNull();
  await press(/Manual external/);
}

test("only the chosen current manual holder can take a spool from a removed printer", async () => {
  const { api } = await holders([current, sensed]);
  await chooseManualHolder();
  api.route(`PUT ${recover}`, { body: {} });
  api.route(`GET ${path}`, { body: { places: [{ ...current, spools: [black] }, sensed], not_placed: [] } });
  await press("Move here");
  expect((await region(current.name).findByRole("link", { name: /ABCDE/ })).getAttribute("href")).toBe(
    "/filament/spools/ABCDE",
  );
  expect(screen.queryByRole("region", { name: former.name })).toBeNull();
  const [request] = api.sent("PUT", recover);
  expect(request?.headers.get("X-Filament-Placement-Review")).toBe(holderReview);
  expect(request?.body).toEqual({
    place: "NEW",
    expected: { place: "NEW", occupants: [], from_place: "PRE" },
  });
});

test("updating a former holder's destination prevents an unconfirmed displacement", async () => {
  const { api, stream } = await holders([{ ...current, spools: [white] }]);
  await chooseManualHolder();
  await buttons("Move here");
  api.route(`GET ${path}`, { body: { places: [former, current], not_placed: [white] } });
  stream.send("spools", {});
  expect((await dialog().findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect((await buttons("Move here")).disabled).toBe(true);
  await press("Back");
  await press("Cancel");
  await waitFor(() => expect(screen.queryByRole("dialog") === null).toBe(true));
  expect(region(former.name).getByRole("link", { name: /ABCDE/ }).getAttribute("href")).toBe("/filament/spools/ABCDE");
});

test("a removed holder cannot move its spool to a reporting printer", async () => {
  await holders([sensed]);
  expect(region(former.name).queryByRole("button", { name: /Move to printer/ })).toBeNull();
  expect(region(former.name).getByRole("link", { name: /ABCDE/ }).getAttribute("href")).toBe("/filament/spools/ABCDE");
});

test("an occupied manual holder offers direct replacement from inventory", async () => {
  const { api } = await holders([{ ...current, spools: [white] }]);
  fireEvent.click(region(current.name).getByRole("button", { name: "Change spool" }));
  await screen.findByRole("dialog");
  await press(/ABCDE/);
  api.route(`PUT ${recover}`, { body: {} });
  api.route(`GET ${path}`, { body: { places: [{ ...current, spools: [black] }], not_placed: [white] } });
  await press("Move here");
  await region(current.name).findByRole("link", { name: /ABCDE/ });
  expect(api.sent("PUT", recover)[0]?.body).toEqual({ place: "NEW", expected: { place: "NEW", occupants: ["FGHJK"] } });
});
