import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, render, screen, waitFor, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import { STREAM } from "../data/changes";
import type { Places, Reported } from "../data/places";
import { AMS, chip, DRYER, h2d, LEFT, places } from "./place-fixtures";

const code = "K2BWN";
const spool = chip(code, "Jade White");
const report = { position: 2, filament: "PLA Support" };
const tag = { kind: "bambu_rfid", value: "AABB", printer: h2d.id, unit_id: 0, slot: 2 };
const second = "455b9f26-8d46-446c-a117-87a180b32f62";
const third = "22b3f526-087b-4fd3-a449-a36c8fb0b97a";
const external = "f90698a7-b99b-4812-b249-e9fe51f733a9";
const region = (name: string) => within(screen.getByRole("region", { name }));
const dialog = () => within(screen.getByRole("dialog"));

async function open(reported: Reported[] = []) {
  const answer: Places = {
    places: places.places.map((p) => {
      if (p.code === AMS) {
        return {
          ...p,
          reported,
          placement_reviews: [
            { position: 2, token: second },
            { position: 3, token: third },
          ],
        };
      }
      return p.code === LEFT ? { ...p, placement_reviews: [{ position: null, token: external }] } : p;
    }),
    not_placed: [spool, chip("F2JWN", "Moss", { has_rfid: true })],
  };
  const api = fakeApi({
    "GET /api/filament/places": { body: answer },
    "GET /api/filament/reusable-spools": { body: { reusable_spools: [] } },
  });
  const stream = api.stream(STREAM);
  window.history.replaceState(null, "", "/filament/places");
  render(<FilamentApp />);
  await screen.findByRole("region", { name: "H2D Workshop A" });
  function saved(destination: string, position: number | null) {
    api.route("GET /api/filament/places", {
      body: {
        places: answer.places.map((p) =>
          p.code === destination ? { ...p, reported: [], spools: [{ ...spool, position }] } : p,
        ),
        not_placed: [],
      },
    });
    api.route(`PUT /api/filament/spools/${code}/place`, { body: {} });
    api.route(`POST /api/filament/spools/${code}/rfid-tag`, { body: {} });
  }
  return { answer, api, user: userEvent.setup(), saved, stream };
}

test("an empty position searches stock by color, place and code and assigns into that position", async () => {
  const { api, user, saved } = await open();
  const target = "H2D Workshop A, position 3";
  await user.click(region(target).getByText("Empty"));
  const search = dialog().getByRole("searchbox", { name: "Find a spool" });
  await user.type(search, "jade holding");
  expect(dialog().getByRole("button", { name: /K2BWN/ })).toBeTruthy();
  expect(dialog().queryByRole("button", { name: /E5NHT/ })).toBeNull();
  await user.type(search, " xxx");
  expect(dialog().getByText("No matching spools.")).toBeTruthy();
  expect(dialog().queryByText("Move here")).toBeNull();
  await user.clear(search);
  await user.type(search, "k2bwn");
  await user.click(dialog().getByRole("button", { name: /K2BWN/ }));
  expect(dialog().getByText(/From Holding to H2D Workshop A · Position 3/)).toBeTruthy();
  await user.click(dialog().getByText("Back"));
  expect((dialog().getByRole("searchbox") as HTMLInputElement).value).toBe("k2bwn");
  await user.click(dialog().getByRole("button", { name: /K2BWN/ }));
  saved(AMS, 3);
  await user.click(dialog().getByRole("button", { name: "Move here" }));
  expect(await region(target).findByRole("link", { name: /K2BWN/ })).toBeTruthy();
  const [move] = api.sent("PUT", `/api/filament/spools/${code}/place`);
  expect(move?.headers.get("X-Filament-Placement-Review")).toBe(third);
  expect(move?.body).toEqual({
    place: AMS,
    position: 3,
    expected: { place: AMS, occupants: [] },
  });
});

test("a mismatch opens the occupied position, explains displacement and allows a retry", async () => {
  const { api, user, saved } = await open([report]);
  await user.click(screen.getByRole("button", { name: "Reported PLA Support here" }));
  expect(dialog().queryByRole("button", { name: /K7Q2M/ })).toBeNull();
  await user.click(dialog().getByRole("button", { name: /K2BWN/ }));
  expect(dialog().getByText(/K7Q2M.*Holding/)).toBeTruthy();
  api.route(`PUT /api/filament/spools/${code}/place`, { status: 409, body: { error: "Spool unavailable." } });
  await user.click(dialog().getByText("Move here"));
  expect((await dialog().findByRole("alert")).textContent).toBe("Spool unavailable.");
  saved(AMS, 2);
  await user.click(dialog().getByText("Move here"));
  expect(await region("H2D Workshop A, position 2").findByRole("link", { name: /K2BWN/ })).toBeTruthy();
});

test("an unclaimed tag lists only untagged spools and confirms the exact RFID link", async () => {
  const { api, user, saved } = await open([{ ...report, rfid_tag: tag }]);
  await user.click(screen.getByText("Reported PLA Support here"));
  expect(dialog().queryByRole("button", { name: /F2JWN/ })).toBeNull();
  await user.click(dialog().getByRole("button", { name: /K2BWN/ }));
  const check = dialog().getByRole("checkbox", { name: /Also link the RFID tag/ }) as HTMLInputElement;
  expect(check.checked).toBe(false);
  await user.click(check);
  saved(AMS, 2);
  await user.click(dialog().getByText("Move here"));
  expect(await region("H2D Workshop A, position 2").findByRole("link", { name: /K2BWN/ })).toBeTruthy();
  const [link] = api.sent("POST", `/api/filament/spools/${code}/rfid-tag`);
  expect(link?.headers.get("X-Filament-Placement-Review")).toBe(second);
  expect(link?.body).toEqual({
    ...tag,
    expected: { place: AMS, occupants: ["K7Q2M"] },
  });
});

test("leaving RFID unchecked records the location only", async () => {
  const { api, user, saved } = await open([{ ...report, rfid_tag: tag }]);
  await user.click(screen.getByText("Reported PLA Support here"));
  await user.click(dialog().getByRole("button", { name: /K2BWN/ }));
  saved(AMS, 2);
  await user.click(dialog().getByText("Move here"));
  expect(await region("H2D Workshop A, position 2").findByRole("link", { name: /K2BWN/ })).toBeTruthy();
  expect(api.sent("PUT", `/api/filament/spools/${code}/place`)[0]?.body).toEqual({
    place: AMS,
    position: 2,
    expected: { place: AMS, occupants: ["K7Q2M"] },
  });
  expect(api.sent("POST", `/api/filament/spools/${code}/rfid-tag`)).toHaveLength(0);
});

test("an untagged spool already in position can be identified without moving it again", async () => {
  const { api, user } = await open([{ ...report, rfid_tag: tag }]);
  await user.click(screen.getByText("Reported PLA Support here"));
  await user.click(dialog().getByRole("button", { name: /K7Q2M/ }));
  const link = dialog().getByRole("button", { name: "Link RFID tag" });
  expect(link.hasAttribute("disabled")).toBe(true);
  await user.click(dialog().getByRole("checkbox"));
  api.route("POST /api/filament/spools/K7Q2M/rfid-tag", { body: {} });
  api.route("GET /api/filament/places", { body: places });
  await user.click(link);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(region("H2D Workshop A, position 2").getByRole("link", { name: /K7Q2M/ })).toBeTruthy();
  await waitFor(() => expect(screen.queryByText("Reported PLA Support here")).toBeNull());
});

test("a new report while confirming blocks replacing an unseen occupant", async () => {
  const { user, stream, saved } = await open([report]);
  await user.click(screen.getByText("Reported PLA Support here"));
  await user.click(dialog().getByRole("button", { name: /F2JWN/ }));
  saved(AMS, 2);
  await act(async () => stream.send("places", {}));
  expect((await dialog().findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect(dialog().getByText("Move here").hasAttribute("disabled")).toBe(true);
});

test("an AMS review for another position cannot authorize this placement", async () => {
  const { api, user } = await open();
  await user.click(region("H2D Workshop A, position 4").getByText("Empty"));
  await user.click(dialog().getByRole("button", { name: /K2BWN/ }));
  await user.click(dialog().getByRole("button", { name: "Move here" }));
  expect((await dialog().findByRole("alert")).getAttribute("data-error")).toBe("stale_placement_review");
  expect(api.sent("PUT", `/api/filament/spools/${code}/place`)).toEqual([]);
});

test("an expired placement proof is not replaced until the user reopens and confirms again", async () => {
  const { answer, api, user, saved, stream } = await open();
  const target = "H2D Workshop A, position 3";
  const path = `/api/filament/spools/${code}/place`;
  const renewed = "e4a8b288-54c2-4162-843b-ca8fbfc41928";
  const pick = async () => {
    await user.click(region(target).getByText("Empty"));
    await user.click(dialog().getByRole("button", { name: /K2BWN/ }));
  };
  await pick();
  api.route("GET /api/filament/places", {
    body: {
      ...answer,
      places: answer.places.map((place) =>
        place.code === AMS ? { ...place, placement_reviews: [{ position: 3, token: renewed }] } : place,
      ),
    },
  });
  await act(async () => stream.send("places", {}));
  api.route(`PUT ${path}`, {
    status: 409,
    body: { code: "stale_placement_review", error: "Choose again." },
  });
  await user.click(dialog().getByRole("button", { name: "Move here" }));
  expect((await dialog().findByRole("alert")).getAttribute("data-error")).toBe("stale_placement_review");
  expect(dialog().getByRole("button", { name: "Move here" })).toHaveProperty("disabled", true);
  expect(api.sent("PUT", path)[0]?.headers.get("X-Filament-Placement-Review")).toBe(third);

  await user.click(dialog().getByRole("button", { name: "Back" }));
  await user.click(dialog().getByRole("button", { name: "Cancel" }));
  await pick();
  saved(AMS, 3);
  await user.click(dialog().getByRole("button", { name: "Move here" }));
  expect((await region(target).findByRole("link", { name: /K2BWN/ })).getAttribute("href")).toBe(
    "/filament/spools/K2BWN",
  );
  expect(api.sent("PUT", path).at(-1)?.headers.get("X-Filament-Placement-Review")).toBe(renewed);
});

for (const [name, destination] of [
  ["Sunlu dryer", DRYER],
  ["H2D Workshop External left", LEFT],
] as const) {
  test(`${name} assigns without a position and can be cancelled`, async () => {
    const { api, user, saved } = await open();
    const add = region(name).getByRole("button", { name: /(?:Assign|Add) a spool/ });
    await user.click(add);
    await user.click(dialog().getByText("Cancel"));
    expect(screen.queryByRole("dialog")).toBeNull();
    await user.click(add);
    await user.click(dialog().getByRole("button", { name: /K2BWN/ }));
    saved(destination, null);
    await user.click(dialog().getByText("Move here"));
    expect(await region(name).findByRole("link", { name: /K2BWN/ })).toBeTruthy();
    const expected = destination === LEFT ? { place: LEFT, occupants: [] } : undefined;
    const [move] = api.sent("PUT", `/api/filament/spools/${code}/place`);
    expect(move?.headers.get("X-Filament-Placement-Review")).toBe(destination === LEFT ? external : null);
    expect(move?.body).toEqual({ place: destination, expected });
  });
}
