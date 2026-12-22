import { describe, expect, test } from "bun:test";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { firstItems } from "../../__tests__/items";
import type { Preview } from "../data/import";
import { DRYER, FILE, IMPORT, openImport, PETG_CABINET, PREVIEW, preview } from "./import-fixtures";

type User = ReturnType<typeof userEvent.setup>;

const button = (name: string | RegExp) => screen.getByRole("button", { name });
const region = (name: string) => screen.getByRole("region", { name });
const select = (name: string | RegExp) => screen.getByRole("combobox", { name }) as HTMLSelectElement;
const radio = (name: string | RegExp) => screen.getByRole("radio", { name }) as HTMLInputElement;
const sentImport = (api: ReturnType<typeof openImport>) => api.sent("POST", "/api/filament/import")[0]?.body;

/** Step 1 with a 3D Filament Profiles file, then Next to step 2. */
async function toFilaments(user: User) {
  await user.click(screen.getByRole("radio", { name: /^3D Filament Profiles/ }));
  await user.upload(screen.getByLabelText("Choose a file"), new File([FILE], "spools.csv"));
  await screen.findByText("3D Filament Profiles CSV · 14 spools · 9 filaments");
  await user.click(button("Next: filaments"));
  await screen.findByRole("region", { name: "Filaments to check" });
}

/** Step 2's choices: a close match, an odd value, and a refill type's name. */
async function chooseFilaments(user: User) {
  await user.selectOptions(select("Choice for Acme PLA Matte · Moss"), "Acme PLA Matte · Olive");
  const differ = region("Values that differ");
  expect(within(differ).getByText("2 filaments · 5 spools")).toBeTruthy();
  expect(within(differ).getByText("2 spools · matched to the catalog")).toBeTruthy();
  expect(within(differ).getByText("3 spools · kept as a custom spool")).toBeTruthy();
  expect(within(differ).getAllByText("on 1 spool · code OAK3")).toHaveLength(2);
  expect(radio(/^3\.2/).checked).toBe(true);
  await user.click(radio(/^32/));
  const types = region("Reusable spool types");
  expect(within(types).getByText("4 refills")).toBeTruthy();
  expect((within(types).getByRole("combobox", { name: "Spool type for 165 g" }) as HTMLInputElement).value).toBe(
    "Sunlu reusable spool",
  );
  await user.type(within(types).getByRole("textbox", { name: "Spool type for 240 g" }), "Bambu reusable");
}

/** Step 3's choices: a close place, a new place left out, one renamed, and the printer spools' place. */
async function choosePlaces(user: User) {
  await user.click(button("Next: places"));
  expect(
    screen.getByText("4 locations in the file. 1 matches one of your places, 1 is close, and 2 are new."),
  ).toBeTruthy();
  const places = region("Places");
  expect(within(places).getByText("4 places · 1 to check")).toBeTruthy();
  expect(within(places).getByText("Same as your Rack A")).toBeTruthy();
  expect(within(places).getByText("2 spools · close to 2 of yours")).toBeTruthy();
  expect(within(places).getByText(/^1 spool · Printer: H3C · Prism3D never puts/)).toBeTruthy();
  expect(within(places).getByText("Go to Holding")).toBeTruthy();
  for (const location of ["spools on a printer", "Cabinet", "Garage", "Attic"]) {
    const options = within(select(`Place for ${location}`));
    expect(options.getByRole("option", { name: "Holding", selected: true })).toBeTruthy();
  }
  await user.selectOptions(select("Place for Cabinet"), "PETG cabinet");
  await user.selectOptions(select("Place for Attic"), "A new place, Attic");
  await user.selectOptions(select("Place for Attic"), "Holding");
  await user.selectOptions(select("Place for Garage"), "A new place, Garage");
  await user.click(button("Rename Garage"));
  await user.type(screen.getByRole("textbox", { name: "New name for Garage" }), "Garage shelf");
  await user.selectOptions(await screen.findByRole("combobox", { name: "Place for spools on a printer" }), "Dryer");
}

/** Step 4: the counts, the spools already here, and what comes over. */
async function checkTheImport(user: User) {
  await user.click(button("Next: check"));
  const tiles = screen
    .getAllByRole("term")
    .slice(0, 4)
    .map(
      (term) => `${term.textContent} ${term.nextSibling?.textContent} · ${term.nextSibling?.nextSibling?.textContent}`,
    );
  expect(tiles).toEqual([
    "Matched to the catalog 2 · 5 spools",
    "Filaments to match 6 · 9 spools",
    "Places 4 · 1 to check · 1 to create",
    "Already here 2 · spools · skipped",
  ]);
  expect(
    screen.getByText("spools.csv from 3D Filament Profiles: 14 spools. 2 are already here and are skipped."),
  ).toBeTruthy();
  const here = region("Already here");
  expect(
    within(here).getByText("These 2 spools came in on an earlier import, so they are left as they are."),
  ).toBeTruthy();
  await user.click(within(here).getByRole("button", { name: "Show the 2 →" }));
  expect(within(here).getByRole("link", { name: "spool C3MWP" }).getAttribute("href")).toBe("/filament/spools/C3MWP");
  expect(within(region("What comes over")).getByText("Print settings for that spool")).toBeTruthy();
}

describe("importing spools: filaments", () => {
  test("filaments to check are filtered by why they are asked about, five at first", async () => {
    const user = userEvent.setup();
    openImport();
    await toFilaments(user);

    expect(screen.getByText(/^spools\.csv · 1 of 8 filaments matched the catalog\./).textContent).toBe(
      "spools.csv · 1 of 8 filaments matched the catalog. Choose for the other 7, confirm 2 filaments whose spools differ, and name the refills’ spool types.",
    );
    const check = region("Filaments to check");
    expect(within(check).getByText("7 filaments · 12 spools")).toBeTruthy();
    expect(within(check).getAllByRole("listitem")).toHaveLength(5);
    expect(within(check).getByText("3 spools · 2 close matches in the catalog")).toBeTruthy();
    expect(within(check).getByText("2 spools · the filament is in the catalog, this color isn’t")).toBeTruthy();
    expect(select("Choice for Acme PLA Matte · Moss").value).toBe("");
    expect(select("Choice for Fizz PLA Silk · Dusk").value).toBe("custom");
    await user.click(button("Show all 7 →"));
    expect(within(check).getAllByRole("listitem")).toHaveLength(7);
    await user.click(button("Not in the catalog"));
    expect(
      within(check)
        .getAllByRole("listitem")
        .map((row) => row.textContent?.split(" spool")[0]),
    ).toEqual(["Woodly PLA · Oak3", "Extra PLA · One1", "Extra PLA · Two1", "Extra PLA · Three1", "Extra PLA · Four1"]);
    await user.click(button("Choose a match"));
    expect(within(check).getAllByRole("listitem")).toHaveLength(1);
  });
});

describe("importing spools: Back and Import", () => {
  test("Back keeps every choice, and Import sends them, then shows My spools", async () => {
    const user = userEvent.setup();
    const api = openImport();
    await toFilaments(user);

    await chooseFilaments(user);
    await choosePlaces(user);
    await user.click(button("Back"));
    expect(select("Choice for Acme PLA Matte · Moss").value).toBe("acme-olive");
    expect(radio(/^32/).checked).toBe(true);
    await user.click(button("Back"));
    await user.selectOptions(select("Currency"), "EUR");
    await user.click(screen.getByRole("checkbox", { name: /used-up spools too/ }));
    await user.click(button("Next: filaments"));
    await user.click(button("Next: places"));
    expect(select("Place for Cabinet").value).toBe(PETG_CABINET);
    expect(select("Place for Attic").value).toBe("");

    await checkTheImport(user);
    await user.click(button("Import 11 spools"));

    expect(await screen.findByRole("heading", { level: 1, name: "Filament" })).toBeTruthy();
    expect(window.location.pathname).toBe("/filament/spools");
    expect(sentImport(api)).toEqual({
      source: "filament_profiles",
      file: FILE,
      currency: "EUR",
      used_up: false,
      filaments: { moss: { color_id: "acme-olive" } },
      differences: { oak: { td: 32 } },
      refills: [
        { empty_grams: 240, name: "Bambu reusable" },
        { empty_grams: 165, reusable_spool_id: "type-sunlu" },
      ],
      places: {
        Garage: { create: true, name: "Garage shelf" },
        Attic: { not_placed: true },
        Cabinet: { place: PETG_CABINET },
      },
      on_printer: { place: DRYER },
    });
  });
});

describe("importing spools: a refusal", () => {
  test("an import the service refuses stays on the last step with its words", async () => {
    const user = userEvent.setup();
    const api = openImport("/filament/import", {
      [IMPORT]: { status: 422, body: { error: "No refill in the file weighs 240 g empty." } },
    });
    await toFilaments(user);
    await user.selectOptions(select("Choice for Acme PLA Matte · Moss"), "Don’t import");
    await user.click(button("Next: places"));
    await user.selectOptions(select("Place for Cabinet"), "A new place, Cabinet");
    await user.click(button("Next: check"));
    await user.click(button("Import 11 spools"));

    expect((await screen.findByRole("alert")).textContent).toBe("No refill in the file weighs 240 g empty.");
    expect(screen.getByRole("listitem", { current: "step" }).textContent).toBe("4Check and import");
    expect(button("Import 11 spools")).toHaveProperty("disabled", false);
    expect(sentImport(api)).toMatchObject({
      currency: "USD",
      used_up: true,
      filaments: { moss: { skip: true } },
      differences: {},
      refills: [{ empty_grams: 165, reusable_spool_id: "type-sunlu" }],
      places: { Garage: { not_placed: true }, Attic: { not_placed: true }, Cabinet: { create: true } },
      on_printer: { not_placed: true },
    });
  });
});

describe("importing spools: nothing to ask", () => {
  test("a file whose filaments and places all match goes straight through", async () => {
    const user = userEvent.setup();
    const [red] = firstItems(preview.filaments, 1);
    const [rack] = firstItems(preview.places.locations, 1);
    const simple: Preview = {
      ...preview,
      file: {
        ...preview.file,
        spools: 2,
        filaments: 1,
        used_up: 0,
        used_up_ids: [],
        prices: { priced: 0, without_currency: 0, currency: null },
      },
      filaments: [red],
      differences: [],
      refills: [],
      places: { locations: [rack], printer_destination: null, not_placed: 0 },
      already_here: [{ source_id: "t1", code: "G7QXA", reason: "tag" }],
      likely_duplicates: [],
      summary: {
        ...preview.summary,
        to_match_filaments: 0,
        to_match_spools: 0,
        places_to_check: 0,
        places_to_create: 0,
        already_here: 1,
      },
    };
    const api = openImport("/filament/import", { [PREVIEW]: { body: simple } });
    await user.click(screen.getByRole("radio", { name: /^3D Filament Profiles/ }));
    await user.upload(screen.getByLabelText("Choose a file"), new File([FILE], "spools.csv"));
    await user.click(await screen.findByRole("button", { name: "Next: filaments" }));

    expect(screen.getByText("spools.csv · 1 of 1 filament matched the catalog.")).toBeTruthy();
    expect(screen.queryByRole("region")).toBeNull();
    await user.click(button("Next: places"));
    expect(
      screen.getByText("1 location in the file. 1 matches one of your places, 0 are close, and 0 are new."),
    ).toBeTruthy();
    expect(screen.queryByText("No location")).toBeNull();
    expect(screen.queryByText("On a printer in the file")).toBeNull();
    await user.click(button("Next: check"));
    expect(
      screen.getByText("spools.csv from 3D Filament Profiles: 2 spools. 1 is already here and is skipped."),
    ).toBeTruthy();
    expect(screen.getByText("This spool is already in your spools, so it is left as it is.")).toBeTruthy();
    expect(screen.queryByRole("region", { name: "Likely duplicates" })).toBeNull();
    await user.click(button("Show the 1 →"));
    expect(within(region("Already here")).getByRole("listitem").textContent).toBe("t1 is spool G7QXA, by its tag");
    await user.click(button("Import 1 spool"));

    expect(await screen.findByRole("heading", { level: 1, name: "Filament" })).toBeTruthy();
    expect(sentImport(api)).toEqual({
      source: "filament_profiles",
      file: FILE,
      used_up: true,
      filaments: {},
      differences: {},
      refills: [],
      places: {},
    });
  });
});

describe("importing spools: likely duplicates", () => {
  test("a used-up one is left out of the card when used-up spools are left out", async () => {
    const user = userEvent.setup();
    const file = { ...preview.file, used_up_ids: ["R2"] };
    openImport("/filament/import", { [PREVIEW]: { body: { ...preview, file } } });
    await user.click(screen.getByRole("radio", { name: /^3D Filament Profiles/ }));
    await user.upload(screen.getByLabelText("Choose a file"), new File([FILE], "spools.csv"));
    // Used-up spools come in unless this is unticked.
    await user.click(await screen.findByRole("checkbox", { name: /used-up spools too/ }));
    await user.click(button("Next: filaments"));
    await user.click(button("Next: places"));
    await user.click(button("Next: check"));

    const card = region("Likely duplicates");
    expect(within(card).getByText("1 spool · ticked to import")).toBeTruthy();
    expect(within(card).queryByText("Acme PLA · Red · code R2")).toBeNull();
    expect(within(card).getByText("Acme PLA · Red · code red1")).toBeTruthy();
  });

  test("each is ticked to import; an unticked one is skipped and leaves the count", async () => {
    const user = userEvent.setup();
    const api = openImport();
    await toFilaments(user);
    await user.click(button("Next: places"));
    await user.click(button("Next: check"));

    const card = region("Likely duplicates");
    expect(within(card).getByText("2 spools · ticked to import")).toBeTruthy();
    expect(
      within(card).getByText(
        "These look like spools you added by hand: the same color and weight. Untick any that is already one of yours, and it is skipped.",
      ),
    ).toBeTruthy();
    expect(within(card).getByText("Acme PLA · Red · code R2")).toBeTruthy();
    expect(within(card).getByText("Looks like your N5RKA: same color, 1000 g")).toBeTruthy();
    expect(within(card).getByText("Looks like your N5RKA, Q5DMX: same color, 1000 g")).toBeTruthy();
    const second = within(card).getByRole("checkbox", { name: "Import Acme PLA · Red · code R2" });
    expect(second).toHaveProperty("checked", true);
    await user.click(second);
    expect(within(card).getByText("1 spool · ticked to import")).toBeTruthy();
    await user.click(within(card).getByRole("checkbox", { name: "Import Acme PLA · Red · code red1" }));
    await user.click(within(card).getByRole("checkbox", { name: "Import Acme PLA · Red · code red1" }));
    await user.click(button("Import 11 spools"));

    await screen.findByRole("heading", { level: 1, name: "Filament" });
    expect(sentImport(api)).toMatchObject({ skip: ["R2"] });
  });

  test("spools of yours that share different weights each show their own", async () => {
    const user = userEvent.setup();
    const yours = [
      { code: "N5RKA", grams: 1000 },
      { code: "Q5DMX", grams: 640 },
    ];
    openImport("/filament/import", {
      [PREVIEW]: { body: { ...preview, likely_duplicates: [{ source_id: "R2", yours }] } },
    });
    await toFilaments(user);
    await user.click(button("Next: places"));
    await user.click(button("Next: check"));

    expect(
      within(region("Likely duplicates")).getByText("Looks like your N5RKA (1000 g), Q5DMX (640 g): same color"),
    ).toBeTruthy();
  });
});

describe("importing spools: moving between steps", () => {
  test("Next and Back put focus on the heading, so the step's fields come next", async () => {
    const user = userEvent.setup();
    openImport();
    const focused = () => document.activeElement?.textContent;
    await toFilaments(user);
    expect(focused()).toBe("Import spools");

    await user.click(button("Next: places"));
    expect(focused()).toBe("Import spools");
    await user.click(button("Back"));
    expect(focused()).toBe("Import spools");
  });
});

describe("importing spools: reusable spool types", () => {
  test("of two types of yours with one name, the second can be chosen", async () => {
    const user = userEvent.setup();
    const sunlu = { name: "Sunlu reusable spool", empty_grams: 165 };
    const refills = [
      {
        ...preview.refills[1],
        reusable_spools: [
          { id: "type-sunlu", ...sunlu },
          { id: "type-sunlu-2", ...sunlu },
        ],
      },
    ];
    const api = openImport("/filament/import", { [PREVIEW]: { body: { ...preview, refills } } });
    await toFilaments(user);
    const field = screen.getByRole("combobox", { name: "Spool type for 165 g" }) as HTMLInputElement;
    expect(field.value).toBe("Sunlu reusable spool");

    await user.clear(field);
    await user.type(field, "Sunlu reusable spool (2)");
    await user.click(button("Next: places"));
    await user.click(button("Back"));
    expect((screen.getByRole("combobox", { name: "Spool type for 165 g" }) as HTMLInputElement).value).toBe(
      "Sunlu reusable spool (2)",
    );
    await user.click(button("Next: places"));
    await user.click(button("Next: check"));
    await user.click(button(/^Import \d+ spools$/));

    await screen.findByRole("heading", { level: 1, name: "Filament" });
    expect(sentImport(api)).toMatchObject({ refills: [{ empty_grams: 165, reusable_spool_id: "type-sunlu-2" }] });
  });
});

describe("importing spools: a new place", () => {
  test("a rename cleared again leaves the file's name", async () => {
    const user = userEvent.setup();
    const api = openImport();
    await toFilaments(user);
    await user.click(button("Next: places"));
    await user.selectOptions(select("Place for Garage"), "A new place, Garage");
    await user.click(button("Rename Garage"));
    const name = screen.getByRole("textbox", { name: "New name for Garage" });
    await user.type(name, "Shed");
    await user.clear(name);
    await user.click(button("Next: check"));
    await user.click(button(/^Import \d+ spools$/));

    await screen.findByRole("heading", { level: 1, name: "Filament" });
    expect((sentImport(api) as { places: Record<string, unknown> }).places["Garage"]).toEqual({ create: true });
  });

  test("places that cannot be read say so, as Places does", async () => {
    const user = userEvent.setup();
    openImport("/filament/import", { "GET /api/filament/places": { status: 500 } });
    await toFilaments(user);
    await user.click(button("Next: places"));

    expect((await screen.findByRole("alert")).textContent).toBe(
      "Your spools could not be read. Reload the page to try again.",
    );
  });

  test("a new location can go to one of your places instead, and is then not renamed", async () => {
    const user = userEvent.setup();
    const api = openImport();
    await toFilaments(user);
    await user.click(button("Next: places"));
    expect(
      screen.getByText("Exact matches keep their place. Other spools go to Holding unless you choose a place."),
    ).toBeTruthy();
    expect([...select("Place for Garage").options].map((option) => option.text)).toEqual([
      "A new place, Garage",
      "Holding",
      "Rack A",
      "PLA cabinet",
      "PETG cabinet",
      "Dryer",
    ]);

    await user.selectOptions(select("Place for Garage"), "Dryer");
    expect(screen.queryByRole("button", { name: "Rename Garage" })).toBeNull();
    await user.click(button("Next: check"));
    await user.click(button(/^Import \d+ spools$/));

    await screen.findByRole("heading", { level: 1, name: "Filament" });
    expect(sentImport(api)).toMatchObject({ places: { Garage: { place: DRYER }, Attic: { not_placed: true } } });
  });
});
