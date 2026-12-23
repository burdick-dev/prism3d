import { afterEach, describe, expect, setSystemTime, test } from "bun:test";
import { fireEvent, screen, within } from "@testing-library/react";
import { firstItems } from "../../__tests__/items";
import type { DryingRun } from "../data/drying";
import { dryingCard as card, inDryer, local, openSpool as open, SPOOL_PATH as PATH, run } from "./drying-fixtures";
import { DRYER } from "./place-fixtures";
import { spool12 } from "./spool-fixtures";

const oven = run("oven", {
  place: null,
  started_at: local("2026-12-02T09:00"),
  temperature_celsius: 50,
  hours: 4,
  notes: "Kitchen oven, tray on the top rack",
});

const rows = () =>
  within(card())
    .queryAllByRole("listitem")
    .map((row) => row.textContent);
const details = () => screen.getByRole("region", { name: "Purchase details" });

/** A phone-width window, for as long as a test needs it. */
const realMatchMedia = window.matchMedia;
function phone() {
  window.matchMedia = ((query: string) => ({
    matches: true,
    media: query,
    addEventListener() {},
    removeEventListener() {},
  })) as unknown as typeof window.matchMedia;
}
afterEach(() => {
  window.matchMedia = realMatchMedia;
});

describe("Drying on a spool's page", () => {
  test("automatic participation shows the spool's time and the session measurements, never manual Edit", async () => {
    const visit = run("visit", {
      automatic_session_id: "session",
      hours: 3 + 40 / 60,
      started_at: local("2026-12-08T15:30"),
      temperature_celsius: null,
      corrected: true,
      session_peak_watts: 48,
      session_energy_kwh: 0.21,
    });
    await open({ ...spool12, drying: [visit] });
    expect(rows()[0]).toBe(
      "Dec 8 · Sunlu dryerDetected automatically · times corrected15:30 to 19:10Session peak 48 W · 0.21 kWhTarget: None recordedCorrect session3 h 40 min",
    );
    expect(within(card()).queryByRole("button", { name: /Edit/ })).toBeNull();
  });

  test("a brief automatic run on a phone never rounds to zero hours or invents missing readings", async () => {
    phone();
    await open({
      ...spool12,
      drying: [run("visit", { automatic_session_id: "session", hours: 2 / 3600, temperature_celsius: null })],
    });
    expect(rows()[0]).toBe(
      "Dec 8 · Sunlu dryerDetected automatically14:00:00 to 14:00:02Target: None recordedCorrect session2 s",
    );
  });

  test("the card lists its runs newest first, and Details says when it last dried", async () => {
    await open({ ...spool12, drying: [run("sunlu"), oven] });

    expect(rows()).toEqual([
      "Dec 8 · Sunlu dryerTyped by a person55 °C · 6 hEdit",
      "Dec 2 · Somewhere elseTyped by a personKitchen oven, tray on the top rack50 °C · 4 hEdit",
    ]);
    expect(within(details()).getByText("Last dried").nextSibling?.textContent).toBe("Dec 8, 2026");
  });

  test("a spool never dried has an empty card and no Last dried", async () => {
    await open(spool12);

    expect(rows()).toEqual([]);
    expect(within(details()).queryByText("Last dried")).toBeNull();
  });
});

describe("Drying an AMS recorded", () => {
  const ams = (more: Partial<DryingRun>) =>
    run("ams", { from_ams: true, place: { code: "h2d-a", name: "H2D A" }, notes: null, ...more });
  const ended = ams({ started_at: local("2026-12-10T08:00"), temperature_celsius: 50, hours: 8 });

  test("a run going on shows the time so far from the AMS, and neither it nor an ended one has Edit", async () => {
    const going = ams({
      id: "ams-now",
      started_at: local("2026-12-12T09:00:00"),
      hours: null,
      unit: "AMS 3H",
      place: { code: "h3c-a", name: "h3c A" },
    });
    setSystemTime(new Date(2026, 11, 12, 10, 20, 30));
    try {
      await open({ ...spool12, drying: [going, ended, run("sunlu")] });
      const history = within(card());
      const runs = history.getAllByRole("listitem");
      expect(runs).toHaveLength(3);
      const [now, before, typed] = firstItems(runs, 3);
      const ongoing = within(now);
      expect(ongoing.getByText("Today · AMS 3H")).toBeTruthy();
      expect(ongoing.getByText("Drying now · from the AMS")).toBeTruthy();
      expect(ongoing.getByText("55 °C · 1 h 20 m so far")).toBeTruthy();
      expect(before.textContent).toBe("Dec 10 · H2D ARecorded from the AMS50 °C · 8 h");
      expect(typed.textContent).toBe("Dec 8 · Sunlu dryerTyped by a person55 °C · 6 hEdit");
      const edit = within(typed).getByRole("button", { name: "Edit drying of Dec 8 · Sunlu dryer" });
      expect(history.getAllByRole("button", { name: /^Edit drying/ })).toEqual([edit]);
    } finally {
      setSystemTime();
    }
  });

  test("on a phone an ended run reads From the AMS", async () => {
    phone();
    await open({ ...spool12, drying: [ended] });

    expect(rows()).toEqual(["Dec 10 · H2D AFrom the AMS50 °C · 8 h"]);
  });
});

describe("Record drying from a spool's page", () => {
  test("Record drying starts in the spool's dryer at the catalog's values, and the run shows once saved", async () => {
    let answer = inDryer;
    const { api, user } = await open(inDryer, {
      [`GET ${PATH}`]: () => ({ body: answer }),
      "POST /api/filament/drying": () => {
        answer = { ...inDryer, drying: [run("new", { spools: [{ code: "K7Q2M", color: "Aqua Blue" }] })] };
        return { status: 201, body: { id: "new" } };
      },
    });

    await user.click(within(card()).getByRole("button", { name: "Record drying" }));
    const dialog = await screen.findByRole("dialog", { name: "Record drying" });
    await within(dialog).findByRole("option", { name: "Sunlu dryer" });
    expect(within(dialog).getByRole("combobox", { name: "Where" })).toHaveProperty("value", DRYER);
    expect(within(dialog).getByText("Aqua Blue").textContent).toBe("Aqua Blue · K7Q2M");
    expect(within(dialog).getByText("Polymaker PolyTerra PLA · catalog 55 °C for 6 h")).toBeTruthy();
    expect(within(dialog).getByRole("textbox", { name: "Temperature" })).toHaveProperty("value", "55");
    expect(within(dialog).getByRole("textbox", { name: "Time" })).toHaveProperty("value", "6");
    fireEvent.change(within(dialog).getByLabelText("Started"), { target: { value: "2026-12-08T14:00" } });
    await user.click(within(dialog).getByRole("button", { name: "Save drying" }));

    expect(api.sent("POST", "/api/filament/drying")[0]?.body).toEqual({
      place: DRYER,
      spools: ["K7Q2M"],
      temperature_celsius: 55,
      hours: 6,
      started_at: local("2026-12-08T14:00"),
      notes: null,
    });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(await screen.findByText("Dec 8 · Sunlu dryer")).toBeTruthy();
    expect(within(details()).getByText("Last dried")).toBeTruthy();
  });

  test("a run somewhere else with another spool suggests the cooler catalog and says where in Notes", async () => {
    const { api, user } = await open(spool12, { "POST /api/filament/drying": { status: 201, body: { id: "new" } } });

    await user.click(within(card()).getByRole("button", { name: "Record drying" }));
    const dialog = await screen.findByRole("dialog", { name: "Record drying" });
    await within(dialog).findByRole("option", { name: "Sunlu dryer" });
    await user.selectOptions(within(dialog).getByRole("combobox", { name: "Where" }), "Somewhere else");
    await user.click(within(dialog).getByRole("button", { name: "+ Pick a spool" }));
    await user.selectOptions(within(dialog).getByRole("combobox", { name: "Pick a spool" }), "M2FZC");
    expect(within(dialog).getByText("Suggested: 55 °C for 6 h")).toBeTruthy();
    expect(
      within(dialog).getByText(/The catalog says 65 °C for spool M2FZC \(Prusament PETG Prusa Orange\)/),
    ).toBeTruthy();
    await user.clear(within(dialog).getByRole("textbox", { name: "Time" }));
    await user.type(within(dialog).getByRole("textbox", { name: "Time" }), "8");
    await user.type(within(dialog).getByRole("textbox", { name: "Notes" }), "  Kitchen oven ");
    await user.click(within(dialog).getByRole("button", { name: "Save drying" }));

    expect(api.sent("POST", "/api/filament/drying")[0]?.body).toMatchObject({
      place: null,
      spools: ["K7Q2M", "M2FZC"],
      temperature_celsius: 55,
      hours: 8,
      notes: "Kitchen oven",
    });
  });

  test("the service's refusal stays in the dialog, and a run needs a spool", async () => {
    const { user } = await open(spool12, {
      "POST /api/filament/drying": { status: 422, body: { error: "A drying run can't start in the future." } },
    });

    await user.click(within(card()).getByRole("button", { name: "Record drying" }));
    const dialog = await screen.findByRole("dialog", { name: "Record drying" });
    await user.click(within(dialog).getByRole("button", { name: "Save drying" }));
    expect(await within(dialog).findByText("A drying run can't start in the future.")).toBeTruthy();

    await user.click(within(dialog).getByRole("button", { name: "Remove spool K7Q2M" }));
    await user.click(within(dialog).getByRole("button", { name: "Save drying" }));
    expect(within(dialog).getByText("Pick a spool.")).toBeTruthy();
  });
});

describe("Edit drying, and what a phone or a used-up spool can do", () => {
  test("Edit drying corrects how hot, how long and when, and says when it ended", async () => {
    const { api, user } = await open(
      { ...spool12, drying: [run("sunlu")] },
      { "PATCH /api/filament/drying/sunlu": { status: 204 } },
    );

    await user.click(within(card()).getByRole("button", { name: "Edit drying of Dec 8 · Sunlu dryer" }));
    const dialog = screen.getByRole("dialog", { name: "Edit drying" });
    expect(within(dialog).getByText("Dec 8 · Sunlu dryer · Aqua Blue · K7Q2M and Prusa Orange · M2FZC")).toBeTruthy();
    expect(within(dialog).getByText("Ended Dec 8 20:00.")).toBeTruthy();
    await user.clear(within(dialog).getByRole("textbox", { name: "Time" }));
    await user.type(within(dialog).getByRole("textbox", { name: "Time" }), "8");
    expect(within(dialog).getByText("Ended Dec 8 22:00.")).toBeTruthy();
    await user.click(within(dialog).getByRole("button", { name: "Save" }));

    expect(api.sent("PATCH", "/api/filament/drying/sunlu")[0]?.body).toEqual({
      temperature_celsius: 55,
      hours: 8,
      started_at: local("2026-12-08T14:00"),
    });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  test("on a phone a run can be recorded but not edited", async () => {
    phone();
    await open({ ...spool12, drying: [run("sunlu")] });

    expect(within(card()).getByRole("button", { name: "Record" })).toBeTruthy();
    expect(within(card()).queryByRole("button", { name: /Edit drying/ })).toBeNull();
  });

  test("a used-up spool keeps its runs but takes no new one, and with none has no card", async () => {
    const usedUp = { archived_at: "2026-12-10T10:00:00Z", archive_reason: "used_up" };
    await open({ ...spool12, ...usedUp, drying: [oven] });
    expect(rows()).toHaveLength(1);
    expect(within(card()).queryByRole("button", { name: "Record drying" })).toBeNull();
  });
});
