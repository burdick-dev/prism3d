import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { Spool, SpoolPlace } from "../data/spools";
import { AMS, CABINET, DRYER, places, RIGHT, SHELF_A } from "./place-fixtures";
import { spool12 } from "./spool-fixtures";

const PATH = "/api/filament/spools/K7Q2M";

async function openSpool(spool: Spool, routes: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", "/filament/spools/K7Q2M");
  const api = fakeApi({ [`GET ${PATH}`]: { body: spool }, "GET /api/filament/places": { body: places }, ...routes });
  render(<FilamentApp />);
  await screen.findByRole("heading", { level: 1, name: "Aqua Blue" });
  return { api, user: userEvent.setup() };
}

const where = () => screen.getByRole("region", { name: "Where it is" });

/** Shelf A, at column 3, row 1. */
const onShelf: SpoolPlace = {
  code: SHELF_A,
  name: "Shelf A",
  kind: "shelf",
  path: "Shelf A, column 3, row 1",
  column: 3,
  row: 1,
  position: null,
};

/** A spool in a printer whose home is Shelf A, column 3, row 1. */
const homed: Spool = { ...spool12, home: { code: SHELF_A, path: "Shelf A, column 3, row 1", column: 3, row: 1 } };

async function openMove(spool: Spool, routes: Parameters<typeof fakeApi>[0] = {}) {
  const opened = await openSpool(spool, routes);
  await opened.user.click(within(where()).getByRole("button", { name: "Move" }));
  const dialog = screen.getByRole("dialog", { name: "Move spool K7Q2M (Polymaker PolyTerra PLA Aqua Blue)" });
  await within(dialog).findByRole("radio", { name: /^Shelf A/ });
  return { ...opened, dialog };
}

describe("where a spool is", () => {
  test("a spool in a printer goes back to its spot with Return to its home", async () => {
    const back: Spool = { ...homed, place: onShelf };
    const { api, user } = await openSpool(homed, { [`POST ${PATH}/return`]: { body: back } });

    expect(within(where()).getByText("H2D Workshop A, position 2")).toBeTruthy();
    expect(within(where()).getByText("Back to Shelf A, column 3, row 1 when it comes out.")).toBeTruthy();
    await user.click(within(where()).getByRole("button", { name: "Return to its home" }));

    expect(api.sent("POST", `${PATH}/return`)).toHaveLength(1);
    expect(within(where()).getByText("Shelf A, column 3, row 1")).toBeTruthy();
    expect(within(where()).queryByRole("button", { name: /Return/ })).toBeNull();
  });
});

describe("Move", () => {
  test("Move lists every place with what it is, and sends a dryer with no spot", async () => {
    const dried: Spool = {
      ...spool12,
      place: {
        code: DRYER,
        name: "Sunlu dryer",
        kind: "dryer",
        path: "Sunlu dryer",
        column: null,
        row: null,
        position: null,
      },
    };
    const { api, user, dialog } = await openMove(spool12, { [`PUT ${PATH}/place`]: { body: dried } });

    const options = within(dialog)
      .getAllByRole("radio")
      .map((radio) => radio.closest("label")?.textContent);
    expect(options).toEqual([
      "Shelf AShelf · 3 columns × 2 rows",
      "Dry cabinetCabinet · 2 rows",
      "Rack CShelf · 4 columns × 6 rows",
      "Sunlu dryerDryer",
      "H2D Workshop AAMS · on H2D Workshop · 4 positions",
      "H2D Workshop External leftExternal holder",
      "H2D Workshop External rightExternal holder",
      "H2D Workshop BAMS · not attached · 1 position",
      "Holding",
    ]);
    await user.click(within(dialog).getByRole("radio", { name: /Sunlu dryer/ }));
    expect(within(dialog).queryByRole("region", { name: /Spot in/ })).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Move" }));

    expect(api.sent("PUT", `${PATH}/place`)[0]?.body).toEqual({ place: DRYER });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByText("Drying", { selector: ".status-pill" })).toBeTruthy();
  });

  test("Move to a shelf sends the column and row chosen", async () => {
    const { api, user, dialog } = await openMove(spool12, {
      [`PUT ${PATH}/place`]: { body: { ...spool12, place: onShelf } },
    });

    await user.click(within(dialog).getByRole("radio", { name: /^Shelf A/ }));
    const picker = within(dialog).getByRole("region", { name: "Spot in Shelf A" });
    await user.click(within(within(picker).getByRole("group", { name: "Column" })).getByRole("button", { name: "3" }));
    await user.click(within(within(picker).getByRole("group", { name: "Row" })).getByRole("button", { name: "1" }));
    await user.click(within(dialog).getByRole("button", { name: "Move" }));

    expect(api.sent("PUT", `${PATH}/place`)[0]?.body).toEqual({ place: SHELF_A, column: 3, row: 1 });
    expect(await within(where()).findByText("Shelf A, column 3, row 1")).toBeTruthy();
  });

  test("Move to a cabinet with one column asks only for the row", async () => {
    const { api, user, dialog } = await openMove(spool12, { [`PUT ${PATH}/place`]: { body: spool12 } });

    await user.click(within(dialog).getByRole("radio", { name: /^Dry cabinet/ }));
    const picker = within(dialog).getByRole("region", { name: "Spot in Dry cabinet" });
    expect(within(picker).queryByRole("group", { name: "Column" })).toBeNull();
    await user.click(within(within(picker).getByRole("group", { name: "Row" })).getByRole("button", { name: "2" }));
    await user.click(within(dialog).getByRole("button", { name: "Move" }));

    expect(api.sent("PUT", `${PATH}/place`)[0]?.body).toEqual({ place: CABINET, row: 2 });
  });

  test("Move starts at the spool's spot, and a column without a row is refused as the service says", async () => {
    const refusal = "Choose a row as well as a column.";
    const { api, user, dialog } = await openMove(
      { ...homed, place: onShelf },
      { [`PUT ${PATH}/place`]: { status: 422, body: { error: refusal } } },
    );

    const picker = within(dialog).getByRole("region", { name: "Spot in Shelf A" });
    const row = within(picker).getByRole("group", { name: "Row" });
    expect(within(row).getByRole("button", { name: "1" }).getAttribute("aria-pressed")).toBe("true");
    expect(within(picker).getByText("Column 3, row 1 is its home.")).toBeTruthy();
    await user.click(within(row).getByRole("button", { name: "1" }));
    await user.click(within(dialog).getByRole("button", { name: "Move" }));

    expect(api.sent("PUT", `${PATH}/place`)[0]?.body).toEqual({ place: SHELF_A, column: 3 });
    expect((await within(dialog).findByRole("alert")).textContent).toBe(refusal);
    await user.click(within(row).getByRole("button", { name: "1" }));
    expect(within(dialog).queryByRole("alert")).toBeNull();
  });

  test("Return to its home in Move puts the spool back on its spot", async () => {
    const { api, user, dialog } = await openMove(homed, {
      [`POST ${PATH}/return`]: { body: { ...homed, place: onShelf } },
    });

    expect(
      screen.getByText(
        "Polymaker PolyTerra PLA · 640 g · in H2D Workshop A, position 2 · its home is Shelf A, column 3, row 1",
      ),
    ).toBeTruthy();
    await user.click(within(dialog).getByRole("button", { name: "Return to its home" }));

    expect(api.sent("POST", `${PATH}/return`)).toHaveLength(1);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(within(where()).getByText("Shelf A, column 3, row 1")).toBeTruthy();
  });
});

describe("Holding", () => {
  test("moving to Holding clears the slot but keeps the spool's home", async () => {
    const { api, user, dialog } = await openMove(homed, {
      [`PUT ${PATH}/place`]: { body: { ...homed, place: null } },
    });
    await user.click(within(dialog).getByRole("radio", { name: "Holding" }));
    expect(within(dialog).queryByRole("region", { name: /Position in/ })).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Move" }));
    expect(await within(where()).findByText("Holding")).toBeTruthy();
    expect(api.sent("PUT", `${PATH}/place`)[0]?.body).toEqual({ place: null });
    expect(within(where()).getByRole("button", { name: "Return to its home" })).toBeTruthy();
    await user.click(within(where()).getByRole("button", { name: "Move" }));
    const move = within(screen.getByRole("dialog"));
    expect(move.getByRole("radio", { name: "Holding", checked: true })).toBeTruthy();
    expect(move.getByText(/in Holding · its home is Shelf A, column 3, row 1/)).toBeTruthy();
  });

  test("a spool in Holding without a home can only be moved", async () => {
    await openSpool({ ...spool12, place: null, home: null });

    expect(within(where()).getByText("Holding")).toBeTruthy();
    expect(
      within(where())
        .getAllByRole("button")
        .map((button) => button.textContent),
    ).toEqual(["Move"]);
  });

  test("a spool in another place with its home's name can still go back home", async () => {
    const twin: SpoolPlace = {
      code: DRYER,
      name: "Shelf A",
      kind: "dryer",
      path: "Shelf A",
      column: null,
      row: null,
      position: null,
    };
    await openSpool({ ...spool12, place: twin, home: { code: SHELF_A, path: "Shelf A", column: null, row: null } });

    expect(within(where()).getByRole("button", { name: "Return to its home" })).toBeTruthy();
  });

  test("a spool taken out of every place can still go back to its storage", async () => {
    await openSpool({ ...spool12, place: null });

    expect(within(where()).getByText("Its home is Shelf A.")).toBeTruthy();
    expect(within(where()).getByRole("button", { name: "Return to its home" })).toBeTruthy();
  });
});

describe("Move toward a spool's home", () => {
  test("choosing its home starts at the home's column and row, and says so", async () => {
    const { api, user, dialog } = await openMove(homed, {
      [`PUT ${PATH}/place`]: { body: { ...homed, place: onShelf } },
    });

    await user.click(within(dialog).getByRole("radio", { name: /^Shelf A/ }));
    const picker = within(dialog).getByRole("region", { name: "Spot in Shelf A" });
    const pressed = (group: string, name: string) =>
      within(within(picker).getByRole("group", { name: group }))
        .getByRole("button", { name })
        .getAttribute("aria-pressed");
    expect(pressed("Column", "3")).toBe("true");
    expect(pressed("Row", "1")).toBe("true");
    expect(within(picker).getByText("Column 3, row 1 is its home.")).toBeTruthy();
    await user.click(within(dialog).getByRole("button", { name: "Move" }));

    expect(api.sent("PUT", `${PATH}/place`)[0]?.body).toEqual({ place: SHELF_A, column: 3, row: 1 });
  });

  test("a home with no spot is named by its place", async () => {
    const loose: Spool = { ...spool12, home: { code: SHELF_A, path: "Shelf A", column: null, row: null } };
    const { user, dialog } = await openMove(loose);

    await user.click(within(dialog).getByRole("radio", { name: /^Shelf A/ }));

    const picker = within(dialog).getByRole("region", { name: "Spot in Shelf A" });
    expect(within(picker).getByText("Its home is Shelf A.")).toBeTruthy();
    expect(within(picker).queryAllByRole("button", { pressed: true })).toHaveLength(0);
  });
});

describe("Move to a printer", () => {
  test("a removed printer's holder is not a destination, even when it still has a spool", async () => {
    const answer = {
      ...places,
      places: places.places.map((place) =>
        place.code === RIGHT ? { ...place, printer: null, attached: false } : place,
      ),
    };
    const { dialog } = await openMove(spool12, { "GET /api/filament/places": { body: answer } });
    expect(within(dialog).queryByRole("radio", { name: /External right/ })).toBeNull();
    expect(within(dialog).getByRole("radio", { name: /External left/ })).toBeTruthy();
  });

  test("Move to an AMS sends the position chosen, and says a printer usually places it", async () => {
    const inAms: SpoolPlace = {
      code: AMS,
      name: "H2D Workshop A",
      kind: "ams",
      path: "H2D Workshop A, position 3",
      column: null,
      row: null,
      position: 3,
    };
    const { api, user, dialog } = await openMove(spool12, {
      [`PUT ${PATH}/place`]: { body: { ...spool12, place: inAms } },
    });

    await user.click(within(dialog).getByRole("radio", { name: /^H2D Workshop A/ }));
    const picker = within(dialog).getByRole("region", { name: "Position in H2D Workshop A" });
    expect(
      within(picker).getByText(
        "A spool in an AMS position is usually placed by the printer when it reads the spool's RFID tag.",
      ),
    ).toBeTruthy();
    await user.click(
      within(within(picker).getByRole("group", { name: "Position" })).getByRole("button", { name: "3" }),
    );
    await user.click(within(dialog).getByRole("button", { name: "Move" }));

    expect(api.sent("PUT", `${PATH}/place`)[0]?.body).toEqual({ place: AMS, position: 3 });
    expect(await within(where()).findByText("H2D Workshop A, position 3")).toBeTruthy();
  });

  test("Move to an external holder sends no spot", async () => {
    const { api, user, dialog } = await openMove(spool12, { [`PUT ${PATH}/place`]: { body: spool12 } });

    await user.click(within(dialog).getByRole("radio", { name: /^H2D Workshop External right/ }));
    expect(within(dialog).queryByRole("region", { name: /^(Spot|Position) in/ })).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Move" }));

    expect(api.sent("PUT", `${PATH}/place`)[0]?.body).toEqual({ place: RIGHT });
  });
});
