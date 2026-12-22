import { describe, expect, test } from "bun:test";
import { render as guest } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { act, render, screen, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import { STREAM } from "../data/changes";
import { type Places, relativeDay } from "../data/places";
import { AMS, chip, h2d, places, RIGHT } from "./place-fixtures";

/** Places with the H2D's AMS and right holder changed, and `notPlaced` in no place. */
function changedPlaces(
  ams: Partial<Places["places"][number]>,
  holder: Partial<Places["places"][number]> = {},
  notPlaced: Places["not_placed"] = [],
): Places {
  return {
    places: places.places.map((entry) => {
      if (entry.code === AMS) return { ...entry, ...ams };
      if (entry.code === RIGHT) return { ...entry, ...holder };
      return entry;
    }),
    not_placed: notPlaced,
  };
}

async function open(answer: Places) {
  window.history.replaceState(null, "", "/filament/places");
  const api = fakeApi({
    "GET /api/filament/places": { body: answer },
    "GET /api/filament/reusable-spools": { body: { reusable_spools: [] } },
  });
  const stream = api.stream(STREAM);
  render(<FilamentApp />);
  await screen.findByRole("region", { name: "Shelf A" });
  return { api, stream, user: userEvent.setup() };
}

const region = (name: string, inside: HTMLElement = document.body) => within(inside).getByRole("region", { name });

const reading = (
  position: number | null,
  color: string | null,
  remaining: number | null,
  linked_code: string | null = null,
) => ({
  position,
  seen_at: "2026-12-12T14:05:00Z",
  loaded: true,
  material: color ? "PLA" : null,
  color,
  remaining,
  linked_code,
});

const empty = (position: number) => ({ ...reading(position, null, null), loaded: false });

const position = (n: number) => within(region(`H2D Workshop A, position ${n}`));

test("Guests see loaded, empty and mismatched printer reports without assignment controls", async () => {
  const body = changedPlaces({
    readings: [reading(1, "#000000", 70), empty(2), reading(3, "#abcdef", 44, "X3CPV")],
    spools: [chip("ABCD2", "Cobalt Blue", { position: 3 })],
  });
  window.history.replaceState(null, "", "/filament/places");
  fakeApi({ "GET /api/filament/places": { body } });
  guest(<FilamentApp />);
  await screen.findByText(/70%/);
  expect(position(2).getByText("Empty")).toBeTruthy();
  expect(position(3).getByText("Mismatch")).toBeTruthy();
  expect(position(3).getByRole("link", { name: /Cobalt Blue/ })).toBeTruthy();
  for (const n of [1, 2, 3]) expect(position(n).queryByRole("button")).toBeNull();
});

test("an AMS 3H shows all seven loaded positions, including a bypass, alongside two inventory spools", async () => {
  const { user } = await open(
    changedPlaces(
      {
        unit_model: "AMS 3H",
        printer: { ...h2d, job_state: "printing" },
        positions: 9,
        spools: [chip("ABCD2", "Cobalt Blue", { position: 1 }), chip("EFGH3", "Pumpkin Orange", { position: 3 })],
        readings: [
          reading(1, "#2355AC", 91, "ABCD2"),
          reading(2, "#FFFFFF", 91),
          reading(3, "#796557", 94, "EFGH3"),
          reading(4, "#000000", 99),
          reading(5, "#676F4C", 61),
          empty(6),
          empty(7),
          reading(8, null, null),
          reading(9, "#6C5139", 100),
        ],
        reported: [
          { position: 3, filament: "Orange PLA" },
          { position: 9, filament: "Orange PLA" },
        ],
      },
      { spools: [] },
    ),
  );
  expect(screen.getByText("Bambu Lab H2D · Printing")).toBeTruthy();
  expect(screen.getByText(/7 loaded · 2 assigned · 1 to review/)).toBeTruthy();
  for (const n of [1, 2, 3, 4, 5, 8, 9]) expect(position(n).queryByText("Empty")).toBeNull();
  for (const n of [6, 7]) expect(position(n).getByText("Empty")).toBeTruthy();
  expect(position(1).getByRole("link", { name: /Cobalt Blue/ })).toBeTruthy();
  expect(position(3).getByRole("link", { name: /Pumpkin Orange/ })).toBeTruthy();
  expect(position(3).getByText(/94%/)).toBeTruthy();
  expect(position(3).getByText("Mismatch")).toBeTruthy();
  expect(position(1).getByText("Assigned")).toBeTruthy();
  expect(position(8).getByText("Not assigned")).toBeTruthy();
  expect(position(8).getByText(/Loaded/)).toBeTruthy();
  expect(position(9).getByText(/100%/)).toBeTruthy();
  await user.click(position(8).getByRole("button"));
  expect(screen.getByRole("dialog", { name: /Position 8/ })).toBeTruthy();
});

test("a loaded position with a linked spool elsewhere offers that spool instead of reporting empty", async () => {
  const { user } = await open(
    changedPlaces({
      readings: [reading(3, "#ffffff", 62, "X3CPV")],
    }),
  );
  await user.click(position(3).getByRole("button", { name: /X3CPV/ }));
  const dialog = within(screen.getByRole("dialog"));
  expect(dialog.getByRole("button", { name: /X3CPV/ })).toBeTruthy();
  expect(dialog.queryByRole("button", { name: /D4GKR/ })).toBeNull();
});

test("Places refreshes when a printer comes back without a spool move", async () => {
  const { api, stream } = await open(changedPlaces({ printer: { ...h2d, offline: true } }));
  expect(screen.getByText(/printer offline/)).toBeTruthy();
  api.route("GET /api/filament/places", {
    body: changedPlaces(
      {},
      {
        readings: [reading(null, "#FFFFFF", 75)],
      },
    ),
  });
  await act(async () => stream.send("places", {}));
  expect(await within(region("H2D Workshop External right")).findByText(/75%/)).toBeTruthy();
  expect(screen.queryByText(/printer offline/)).toBeNull();
});

test("an empty report does not hide a later manual assignment or pretend it was loaded", async () => {
  await open(
    changedPlaces({
      readings: [empty(1)],
      printer: { ...h2d, offline: true, job_state: "printing" },
    }),
  );
  expect(screen.getByText(/Offline · last reported/)).toBeTruthy();
  expect(position(1).getByText("Printer reports empty")).toBeTruthy();
  expect(position(1).getByRole("link", { name: /Recorded here: Bambu Green/ })).toBeTruthy();
  expect(
    position(1)
      .getByRole("link", { name: /Review mismatch/ })
      .getAttribute("href"),
  ).toBe("/filament/spools/C3MWP");
  expect(position(4).queryByText("Empty")).toBeNull();
});

test("an unclaimed tag can be reviewed from a mismatch without guessing the roll", async () => {
  const { user } = await open(
    changedPlaces({
      readings: [reading(1, "#FFFFFF", null)],
      printer: { ...h2d, job_state: "paused" },
      reported: [
        {
          position: 1,
          filament: "White PLA",
          rfid_tag: {
            kind: "bambu_rfid",
            value: "BEEF",
            unit_id: 0,
            slot: 1,
            printer: h2d.id,
          },
        },
      ],
    }),
  );
  expect(screen.getByText(/Bambu Lab H2D · Paused/)).toBeTruthy();
  await user.click(position(1).getByRole("button", { name: /Review mismatch/ }));
  await user.click(within(screen.getByRole("dialog")).getByRole("button", { name: /D4GKR/ }));
  expect(screen.getByRole("checkbox", { name: /Also link/, checked: false })).toBeTruthy();
  expect(screen.getByText(/C3MWP to Holding/)).toBeTruthy();
});

test("a percentage update keeps confirmation open, but a new report blocks it", async () => {
  const reported = reading(3, "#FFFFFF", 62);
  const { api, user, stream } = await open(changedPlaces({ readings: [reported] }));
  await user.click(position(3).getByRole("button", { name: /Assign spool/ }));
  await user.click(within(screen.getByRole("dialog")).getByRole("button", { name: /D4GKR/ }));
  const update = async (next: typeof reported) => {
    api.route("GET /api/filament/places", { body: changedPlaces({ readings: [next] }) });
    await act(async () => stream.send("places", {}));
  };
  await update({ ...reported, remaining: 59 });
  expect(await position(3).findByText(/59%/)).toBeTruthy();
  expect(screen.getByText("Move here").hasAttribute("disabled")).toBe(false);
  await update({ ...reported, seen_at: "2026-12-12T15:00:00Z" });
  expect(await screen.findByRole("alert")).toBeTruthy();
  expect(screen.getByText("Move here").hasAttribute("disabled")).toBe(true);
});

describe("what printers report on Places", () => {
  test("a position whose report differs from its spool says what the printer reported there", async () => {
    await open(
      changedPlaces(
        { reported: [{ position: 2, filament: "Orange PETG" }] },
        { reported: [{ position: null, filament: "Black PLA" }] },
      ),
    );

    const ams = region("H2D Workshop A");
    const position = (n: number) => region(`H2D Workshop A, position ${n}`, ams);
    expect(within(position(2)).getByText("Reported Orange PETG here")).toBeTruthy();
    expect(within(position(2)).getByText("Aqua Blue").textContent).toBe("Aqua Blue · K7Q2M");
    expect(within(position(1)).queryByText(/^Reported/)).toBeNull();
    expect(within(region("H2D Workshop External right")).getByText("Reported Black PLA here")).toBeTruthy();
  });

  test("an AMS on a printer that is offline says so", async () => {
    await open(changedPlaces({ printer: { ...h2d, offline: true } }));

    expect(within(region("H2D Workshop A")).getByText("AMS 2 Pro · printer offline")).toBeTruthy();
  });

  test("a spool taken out of a printer says where from and when, and still offers Return", async () => {
    const out = chip("K2BWN", "Charcoal", {
      home: "Shelf A, column 3, row 1",
      taken_out: { from: "H2D Workshop A, position 3", at: new Date().toISOString() },
    });
    await open(changedPlaces({}, {}, [out]));

    const notPlaced = region("Holding");
    const link = within(notPlaced).getByRole("link", { name: /Charcoal · K2BWN/ });
    expect(link.textContent).toBe(
      "Charcoal · K2BWNPanchroma Basic PLA · 1,000 g · taken out of H2D Workshop A, position 3 today",
    );
    expect(
      within(notPlaced).getByRole("button", { name: "Return spool K2BWN to Shelf A, column 3, row 1" }),
    ).toBeTruthy();
  });
});

describe("relativeDay", () => {
  const now = new Date(2026, 11, 12, 9, 30);

  test("reads today, yesterday, then the day", () => {
    expect(relativeDay(new Date(2026, 11, 12, 0, 5).toISOString(), now)).toBe("today");
    expect(relativeDay(new Date(2026, 11, 11, 23, 50).toISOString(), now)).toBe("yesterday");
    expect(relativeDay(new Date(2026, 11, 8, 12, 0).toISOString(), now)).toBe("on Dec 8");
  });

  test("a position's note says what the printer's report cannot settle about it", async () => {
    await open(changedPlaces({ notes: [{ position: 1, note: "may_be_on_external_holder" }] }, {}));

    const ams = region("H2D Workshop A");
    expect(
      within(region("H2D Workshop A, position 1", ams)).getByText("Its spool may be on the external holder."),
    ).toBeTruthy();
    expect(within(region("H2D Workshop A, position 2", ams)).queryByText(/external holder/)).toBeNull();
  });
});
