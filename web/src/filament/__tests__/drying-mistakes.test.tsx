import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { OnePlace } from "../data/places";
import { dryingCard, inDryer, openSpool, run, SPOOL_PATH } from "./drying-fixtures";
import { CODES, DRYER, places } from "./place-fixtures";
import { shelf, spool12 } from "./spool-fixtures";

const recordDialog = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.click(within(dryingCard()).getByRole("button", { name: "Record drying" }));
  return screen.findByRole("dialog", { name: "Record drying" });
};

describe("Drying keeps what the person did not change", () => {
  test("Edit drying sends a run's exact hours and start back when only the temperature changes", async () => {
    // 4 h 15 min, started at an instant that is not a whole minute in every zone.
    const odd = run("odd", { hours: 4.25, started_at: "2026-11-01T06:30:15.000Z" });
    const { api, user } = await openSpool(
      { ...spool12, drying: [odd] },
      { "PATCH /api/filament/drying/odd": { status: 204 } },
    );

    await user.click(within(dryingCard()).getByRole("button", { name: /^Edit drying of / }));
    const dialog = screen.getByRole("dialog", { name: "Edit drying" });
    expect(within(dialog).getByRole("textbox", { name: "Time" })).toHaveProperty("value", "4.25");
    await user.clear(within(dialog).getByRole("textbox", { name: "Temperature" }));
    await user.type(within(dialog).getByRole("textbox", { name: "Temperature" }), "60");
    await user.click(within(dialog).getByRole("button", { name: "Save" }));

    expect(api.sent("PATCH", "/api/filament/drying/odd")[0]?.body).toEqual({
      temperature_celsius: 60,
      hours: 4.25,
      started_at: "2026-11-01T06:30:15.000Z",
    });
  });
});

describe("Drying refuses what it can't read", () => {
  for (const [field, typed, error] of [
    ["Temperature", "-6", "Type the temperature in whole °C."],
    ["Temperature", "1 50", "Type the temperature in whole °C."],
    ["Temperature", "200", "Type a temperature from 1 to 150 °C."],
    ["Time", "4..5", "Type how long it dried, in hours."],
    ["Time", "9999999999", "Type how long it dried, up to 168 h."],
  ]) {
    test(`${field} "${typed}" is refused before anything is sent`, async () => {
      const { api, user } = await openSpool({ ...spool12, drying: [run("sunlu")] });

      await user.click(within(dryingCard()).getByRole("button", { name: /^Edit drying of / }));
      const dialog = screen.getByRole("dialog", { name: "Edit drying" });
      await user.clear(within(dialog).getByRole("textbox", { name: field }));
      await user.type(within(dialog).getByRole("textbox", { name: field }), typed);
      await user.click(within(dialog).getByRole("button", { name: "Save" }));

      expect(within(dialog).getByText(error)).toBeTruthy();
      expect(api.sent("PATCH", "/api/filament/drying/sunlu")).toEqual([]);
    });
  }

  test("units typed after a number are read: 55 °C and 6 h", async () => {
    const { api, user } = await openSpool(spool12, { "POST /api/filament/drying": { status: 201, body: { id: "n" } } });
    const dialog = await recordDialog(user);
    for (const [field, typed] of [
      ["Temperature", "55 °C"],
      ["Time", "6,5 h"],
    ]) {
      await user.clear(within(dialog).getByRole("textbox", { name: field }));
      await user.type(within(dialog).getByRole("textbox", { name: field }), typed);
    }
    await user.click(within(dialog).getByRole("button", { name: "Save drying" }));

    expect(api.sent("POST", "/api/filament/drying")[0]?.body).toMatchObject({ temperature_celsius: 55, hours: 6.5 });
  });
});

describe("Drying says when a read fails", () => {
  test("without its dryers, Record drying says so and saves somewhere else, as Where shows", async () => {
    const { api, user } = await openSpool(inDryer, {
      "GET /api/filament/places": { status: 500 },
      "POST /api/filament/drying": { status: 201, body: { id: "n" } },
    });
    const dialog = await recordDialog(user);

    expect(await within(dialog).findByText(/Your dryers and spools could not be read/)).toBeTruthy();
    expect(within(dialog).getByRole("combobox", { name: "Where" })).toHaveProperty("value", "");
    await user.click(within(dialog).getByRole("button", { name: "Save drying" }));
    expect(api.sent("POST", "/api/filament/drying")[0]?.body).toMatchObject({ place_id: null, spools: ["K7Q2M"] });
  });

  test("a run saved but not read back says so, and its old runs can't be edited from there", async () => {
    const dried = { ...spool12, drying: [run("sunlu")] };
    let saved = false;
    const { user } = await openSpool(dried, {
      [`GET ${SPOOL_PATH}`]: () => (saved ? { status: 500 } : { body: dried }),
      "POST /api/filament/drying": () => {
        saved = true;
        return { status: 201, body: { id: "n" } };
      },
    });
    expect(within(dryingCard()).getByRole("button", { name: /^Edit drying of / })).toBeTruthy();
    const dialog = await recordDialog(user);
    await within(dialog).findByRole("option", { name: "Sunlu dryer" });
    await user.click(within(dialog).getByRole("button", { name: "Save drying" }));

    expect(
      await within(dryingCard()).findByText(/The drying was saved, but this spool could not be read again/),
    ).toBeTruthy();
    expect(within(dryingCard()).queryByRole("button", { name: /^Edit drying of / })).toBeNull();
  });

  test("Save waits for the dryers, so a spool in one is not saved somewhere else", async () => {
    let release = () => {};
    const loaded = new Promise<void>((resolve) => {
      release = resolve;
    });
    const { api, user } = await openSpool(inDryer, {
      "GET /api/filament/places": async () => {
        await loaded;
        return { body: places };
      },
      "POST /api/filament/drying": { status: 201, body: { id: "n" } },
    });
    const dialog = await recordDialog(user);

    expect(within(dialog).getByRole("button", { name: "Save drying" })).toHaveProperty("disabled", true);
    release();
    await within(dialog).findByRole("option", { name: "Sunlu dryer" });
    await user.click(within(dialog).getByRole("button", { name: "Save drying" }));
    expect(api.sent("POST", "/api/filament/drying")[0]?.body).toMatchObject({ place_id: DRYER });
  });

  test("a dryer's page read again after drying keeps its spools and says it could not be read", async () => {
    const sunlu: OnePlace = {
      place: {
        id: DRYER,
        code: CODES[DRYER],
        name: "Sunlu dryer",
        kind: "dryer",
        path: "Sunlu dryer",
        columns: null,
        rows: null,
        dehumidifier: false,
        last_dried: null,
      },
      shelf,
    };
    let saved = false;
    window.history.replaceState(null, "", `/filament/places/${CODES[DRYER]}`);
    fakeApi({
      [`GET /api/filament/places/${CODES[DRYER]}`]: () => (saved ? { status: 500 } : { body: sunlu }),
      "GET /api/filament/places": { status: 500 },
      "GET /api/filament/spools": { body: shelf },
      "POST /api/filament/drying": () => {
        saved = true;
        return { status: 201, body: { id: "n" } };
      },
    });
    render(<FilamentApp />);
    await screen.findByRole("heading", { level: 1, name: "Sunlu dryer" });
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Record drying" }));
    const dialog = await screen.findByRole("dialog", { name: "Record drying" });
    await user.click(within(dialog).getByRole("button", { name: "Save drying" }));

    expect(await screen.findByText("Your spools could not be read. Reload the page to try again.")).toBeTruthy();
    expect(screen.getByText("Dryer · 3 spools")).toBeTruthy();
  });
});
