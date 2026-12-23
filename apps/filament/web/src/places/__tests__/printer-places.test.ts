import { expect, test } from "bun:test";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import { type Places, relativeDay } from "../../data/places";
import type { PrinterReading } from "../../data/printer-places";
import { AMS, chip, h2d, places, RIGHT } from "./answers";
import { dialog, mountPlaces, path, region, streamPath, usePlaceFixture } from "./fixture";

usePlaceFixture();

function changed(
  ams: Partial<Places["places"][number]>,
  holder: Partial<Places["places"][number]> = {},
  holding: Places["not_placed"] = [],
): Places {
  return {
    places: places.places.map((entry) => {
      if (entry.code === AMS) return { ...entry, ...ams };
      if (entry.code === RIGHT) return { ...entry, ...holder };
      return entry;
    }),
    not_placed: holding,
  };
}

async function open(body: Places, guest = false) {
  const { api } = await mountPlaces(
    { [`GET ${path}`]: { body } },
    {
      beforeMount: (api) => {
        api.stream(streamPath);
      },
      ...(guest ? { access: { role: "guest" } } : {}),
    },
  );
  await screen.findByRole("region", { name: "H2D Workshop A" });
  const stream = api.stream(streamPath);
  return (next: Places) => {
    api.route(`GET ${path}`, { body: next });
    stream.send("places", {});
  };
}

const reading = (
  position: number | null,
  color: string | null,
  remaining: number | null,
  linked_code: string | null = null,
): PrinterReading => ({
  position,
  seen_at: "2026-12-12T14:05:00Z",
  loaded: true,
  material: color ? "PLA" : null,
  color,
  remaining,
  linked_code,
});
const empty = (position: number) => ({ ...reading(position, null, null), loaded: false });
const slot = (number: number) => region(`H2D Workshop A, position ${number}`);

test("guests can inspect loaded, empty and mismatched printer places without assignment", async () => {
  await open(
    changed({
      readings: [reading(1, "#000000", 70), empty(2), reading(3, "#abcdef", 44, "X3CPV")],
      spools: [chip("ABCD2", "Cobalt Blue", { position: 3 })],
    }),
    true,
  );
  expect(slot(1).getByText("PLA · 70%").textContent).toBe("PLA · 70%");
  expect(slot(2).queryByRole("link")).toBeNull();
  expect(
    slot(3)
      .getByRole("link", { name: /Cobalt Blue/ })
      .getAttribute("href"),
  ).toBe("/filament/spools/ABCD2");
  for (const number of [1, 2, 3]) expect(slot(number).queryByRole("button")).toBeNull();
});

test("a nine-position AMS keeps report roles and assigned inventory separate", async () => {
  await open(
    changed(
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
  expect(
    slot(1)
      .getByRole("link", { name: /Cobalt Blue/ })
      .getAttribute("href"),
  ).toBe("/filament/spools/ABCD2");
  expect(
    slot(3)
      .getByRole("link", { name: /Pumpkin Orange/ })
      .getAttribute("href"),
  ).toBe("/filament/spools/EFGH3");
  for (const number of [6, 7]) expect(slot(number).queryByRole("link")).toBeNull();
  for (const number of [2, 4, 5, 8, 9])
    expect(slot(number).getByRole("button", { name: /Assign spool/ }).tagName).toBe("BUTTON");
  fireEvent.click(slot(8).getByRole("button", { name: /Assign spool/ }));
  expect((await screen.findByRole("dialog", { name: /Position 8/ })).tagName).toBe("DIALOG");
});

test("a linked spool in another place is the only choice in its reported slot", async () => {
  await open(changed({ readings: [reading(3, "#ffffff", 62, "X3CPV")] }));
  fireEvent.click(slot(3).getByRole("button", { name: /X3CPV/ }));
  const choice = await screen.findByRole("button", { name: /X3CPV/ });
  expect(choice.tagName).toBe("BUTTON");
  expect(screen.queryByRole("button", { name: /D4GKR/ })).toBeNull();
});

test("Places refreshes when a printer comes back without any spool moving", async () => {
  const refresh = await open(changed({ printer: { ...h2d, offline: true } }));
  expect(region("H2D Workshop A").getByText("AMS 2 Pro · printer offline").textContent).toBe(
    "AMS 2 Pro · printer offline",
  );
  refresh(changed({}, { readings: [reading(null, "FFFFFF", 75)] }));
  const holder = region("H2D Workshop External right");
  expect((await holder.findByText("Printer: PLA · 75%")).textContent).toBe("Printer: PLA · 75%");
  expect(region("H2D Workshop A").queryByText("AMS 2 Pro · printer offline")).toBeNull();
});

test("an empty report cannot hide a manual assignment and Review opens its spool", async () => {
  await open(changed({ readings: [empty(1)], printer: { ...h2d, offline: true, job_state: "printing" } }));
  expect(
    slot(1)
      .getByRole("link", { name: /Recorded here: Bambu Green/ })
      .getAttribute("href"),
  ).toBe("/filament/spools/C3MWP");
  expect(slot(1).getByRole("link", { name: "Review mismatch →" }).getAttribute("href")).toBe("/filament/spools/C3MWP");
  expect(
    slot(4).getByRole("button", { name: "Assign a spool to H2D Workshop A, position 4" }).textContent?.trim(),
  ).toBe("Assign a spool");
});

test("reviewing an unclaimed tag on a loaded mismatch does not automatically link it", async () => {
  await open(
    changed({
      readings: [reading(1, "#FFFFFF", null)],
      reported: [
        {
          position: 1,
          filament: "White PLA",
          rfid_tag: { kind: "bambu_rfid", value: "BEEF", unit_id: 0, slot: 1, printer: h2d.id },
        },
      ],
    }),
  );
  fireEvent.click(slot(1).getByRole("button", { name: "Review mismatch →" }));
  fireEvent.click(await screen.findByRole("button", { name: /D4GKR/ }));
  expect((await screen.findByRole<HTMLInputElement>("checkbox", { name: /Also link/ })).checked).toBe(false);
});

test("percentage changes alone keep confirmation valid but a new observation blocks it", async () => {
  const reported = reading(3, "#FFFFFF", 62);
  const refresh = await open(changed({ readings: [reported] }));
  fireEvent.click(slot(3).getByRole("button", { name: /Assign spool/ }));
  fireEvent.click(await screen.findByRole("button", { name: /D4GKR/ }));
  const move = await screen.findByRole<HTMLButtonElement>("button", { name: "Move here" });
  refresh(changed({ readings: [{ ...reported, remaining: 59 }] }));
  await slot(3).findByRole("button", { name: /59%/ });
  expect(move.disabled).toBe(false);
  refresh(changed({ readings: [{ ...reported, seen_at: "2026-12-12T15:00:00Z" }] }));
  expect((await dialog().findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect(move.disabled).toBe(true);
});

test("a differing report is scoped to the printer position or holder that sent it", async () => {
  await open(
    changed(
      { reported: [{ position: 2, filament: "Orange PETG" }] },
      { reported: [{ position: null, filament: "Black PLA" }] },
    ),
  );
  expect(slot(2).getByRole("button", { name: "Reported Orange PETG here" }).tagName).toBe("BUTTON");
  expect(slot(2).getByRole("link", { name: /K7Q2M/ }).getAttribute("href")).toBe("/filament/spools/K7Q2M");
  expect(slot(1).queryByRole("button", { name: /Reported/ })).toBeNull();
  expect(region("H2D Workshop External right").getByRole("button", { name: "Reported Black PLA here" }).tagName).toBe(
    "BUTTON",
  );
});

test("a spool removed by a printer still offers Return to its exact home", async () => {
  const roll = chip("K2BWN", "Charcoal", {
    home: "Shelf A, column 3, row 1",
    taken_out: { from: "H2D Workshop A, position 3", at: "2026-12-12T09:00:00Z" },
  });
  await open(changed({}, {}, [roll]));
  const holding = region("Holding");
  expect(holding.getByRole("link", { name: /H2D Workshop A, position 3/ }).getAttribute("href")).toBe(
    "/filament/spools/K2BWN",
  );
  expect(holding.getByRole("button", { name: "Return spool K2BWN to Shelf A, column 3, row 1" }).tagName).toBe(
    "BUTTON",
  );
});

test("relative inspection days use midnight in the person's timezone", () => {
  const today = new Date(2026, 11, 12, 9, 30);
  expect(relativeDay(new Date(2026, 11, 12, 0, 5).toISOString(), today)).toBe("today");
  expect(relativeDay(new Date(2026, 11, 11, 23, 50).toISOString(), today)).toBe("yesterday");
  expect(relativeDay(new Date(2026, 11, 8, 12, 0).toISOString(), today)).toBe("on Dec 8");
});

test("an uncertain reading adds its note only to the affected position", async () => {
  await open(changed({ notes: [{ position: 1, note: "may_be_on_external_holder" }] }));
  await waitFor(() =>
    expect(slot(1).getByText("Its spool may be on the external holder.").textContent).toBe(
      "Its spool may be on the external holder.",
    ),
  );
  expect(slot(2).queryByText("Its spool may be on the external holder.")).toBeNull();
});
