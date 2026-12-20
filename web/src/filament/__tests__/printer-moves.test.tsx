import { describe, expect, test } from "bun:test";
import { render, screen, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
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
  fakeApi({
    "GET /api/filament/places": { body: answer },
    "GET /api/filament/reusable-spools": { body: { reusable_spools: [] } },
  });
  render(<FilamentApp />);
  await screen.findByRole("region", { name: "Shelf A" });
}

const region = (name: string, inside: HTMLElement = document.body) => within(inside).getByRole("region", { name });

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

    const notPlaced = region("Not placed");
    const link = within(notPlaced).getByRole("link", { name: /Charcoal · K2BWN/ });
    expect(link.textContent).toContain("Panchroma Basic PLA · 1,000 g · taken out of H2D Workshop A, position 3 today");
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
