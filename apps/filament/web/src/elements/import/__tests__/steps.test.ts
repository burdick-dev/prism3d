import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import { dryer, fileText, noChoices, petgCabinet, places, preview } from "../../../import/__tests__/sample";
import {
  button,
  choose,
  click,
  enter,
  field,
  previewFile,
  radio,
  region,
  select,
  toCheck,
  toFilaments,
  toPlaces,
} from "./actions";
import { importRequest, mountImport, placesRequest, previewRequest, resetImport } from "./fixture";

afterEach(resetImport);

test("filaments are filtered by match reason, with five shown before Show all", async () => {
  await mountImport();
  await toFilaments();

  const check = within(region("Filaments to check"));
  expect(check.getAllByRole("listitem")).toHaveLength(5);
  expect(select("Choice for Acme PLA Matte · Moss").value).toBe("");
  expect(select("Choice for Fizz PLA Silk · Dusk").value).toBe("custom");
  click("Show all 7 →");
  await waitFor(() => expect(check.getAllByRole("listitem")).toHaveLength(7));
  click("Not in the catalog");
  await waitFor(() => expect(check.getAllByRole("listitem")).toHaveLength(5));
  expect(screen.queryByRole("combobox", { name: "Choice for Acme PLA Matte · Moss" })).toBeNull();
  click("Choose a match");
  await waitFor(() => expect(check.getAllByRole("listitem")).toHaveLength(1));
  expect(check.getByRole("button", { name: "Choose a match", pressed: true }).getAttribute("aria-pressed")).toBe(
    "true",
  );
});

test("Back keeps each decision and a successful import sends those choices before opening My spools", async () => {
  const { sent, shown } = await mountImport();
  await toFilaments();
  choose("Choice for Acme PLA Matte · Moss", "acme-olive");
  expect(radio(/^3\.2/).checked).toBe(true);
  fireEvent.click(radio(/^32/));
  expect(field("Spool type for 165 g").value).toBe("Sunlu reusable spool");
  enter("Spool type for 240 g", "Bambu reusable");
  click("Next: places");
  await shown.updateComplete;
  const printer = select("Place for spools on a printer");
  await within(printer).findByRole("option", { name: "Dryer" });
  choose("Place for Cabinet", petgCabinet);
  choose("Place for Attic", "new");
  await shown.updateComplete;
  expect(button("Rename Attic").disabled).toBe(false);
  choose("Place for Attic", "");
  choose("Place for Garage", "new");
  await shown.updateComplete;
  expect(screen.queryByRole("button", { name: "Rename Attic" })).toBeNull();
  click("Rename Garage");
  await shown.updateComplete;
  enter("New name for Garage", "Garage shelf");
  choose("Place for spools on a printer", dryer);
  click("Back");
  await shown.updateComplete;
  expect(select("Choice for Acme PLA Matte · Moss").value).toBe("acme-olive");
  expect(radio(/^32/).checked).toBe(true);
  click("Back");
  await shown.updateComplete;
  choose("Currency", "EUR");
  fireEvent.click(screen.getByRole("checkbox", { name: /used-up spools too/ }));
  click("Next: filaments");
  await shown.updateComplete;
  click("Next: places");
  await shown.updateComplete;
  expect(select("Place for Cabinet").value).toBe(petgCabinet);
  expect(select("Place for Attic").value).toBe("");
  click("Next: check");
  await shown.updateComplete;
  click("Show the 2 →");
  await shown.updateComplete;
  expect(screen.getByRole("link", { name: "spool C3MWP" }).getAttribute("href")).toBe("/filament/spools/C3MWP");
  click("Import 11 spools");
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools"));

  expect(sent(importRequest)).toEqual({
    source: "filament_profiles",
    file: fileText,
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
      Cabinet: { place: petgCabinet },
    },
    on_printer: { place: dryer },
  });
});

test("a refused import stays on Check and can be retried without losing the draft", async () => {
  const { sent, route } = await mountImport({
    [importRequest]: { status: 422, body: { error: "No refill in the file weighs 240 g empty." } },
  });
  await toFilaments();
  choose("Choice for Acme PLA Matte · Moss", "skip");
  click("Next: places");
  await screen.findByRole("region", { name: "Places" });
  choose("Place for Cabinet", "new");
  click("Next: check");
  await screen.findByRole("button", { name: "Import 11 spools" });
  click("Import 11 spools");

  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("import-failed");
  const steps = within(screen.getByRole("list", { name: "Steps" }));
  expect(steps.getAllByRole("listitem").indexOf(steps.getByRole("listitem", { current: "step" }))).toBe(3);
  const before = sent(importRequest);
  expect(before).toMatchObject({ filaments: { moss: { skip: true } }, places: { Cabinet: { create: true } } });
  route(importRequest, { status: 201, body: { spools: 11, codes: ["F4JTZ"] } });
  expect(button("Import 11 spools").disabled).toBe(false);
  click("Import 11 spools");
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools"));
  expect(sent(importRequest)).toEqual(before);
});

test("an exact match requires no filament or place decisions and exposes a tag link for an existing spool", async () => {
  const { sent } = await mountImport({ [previewRequest]: { body: noChoices } });
  await toFilaments();
  expect(screen.queryByRole("region")).toBeNull();
  click("Next: places");
  await screen.findByRole("region", { name: "Places" });
  expect(screen.queryByRole("combobox")).toBeNull();
  click("Next: check");
  expect(await screen.findByRole("region", { name: "Already here" })).not.toBeNull();
  expect(screen.queryByRole("region", { name: "Likely duplicates" })).toBeNull();
  click("Show the 1 →");
  expect((await screen.findByRole("link", { name: "spool G7QXA" })).getAttribute("href")).toBe(
    "/filament/spools/G7QXA",
  );
  click("Import 1 spool");
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools"));
  expect(sent(importRequest)).toEqual({
    source: "filament_profiles",
    file: fileText,
    used_up: true,
    filaments: {},
    differences: {},
    refills: [],
    places: {},
  });
});

test("excluding used-up spools leaves their likely duplicates out of review", async () => {
  const file = { ...preview.file, used_up_ids: ["R2"] };
  await mountImport({ [previewRequest]: { body: { ...preview, file } } });
  await previewFile();
  fireEvent.click(screen.getByRole("checkbox", { name: /used-up spools too/ }));
  click("Next: filaments");
  await screen.findByRole("button", { name: "Next: places" });
  click("Next: places");
  await screen.findByRole("button", { name: "Next: check" });
  click("Next: check");
  const card = within(await screen.findByRole("region", { name: "Likely duplicates" }));
  expect(card.getByRole("checkbox", { name: "Import Acme PLA · Red · code red1" })).toHaveProperty("checked", true);
  expect(card.queryByRole("checkbox", { name: "Import Acme PLA · Red · code R2" })).toBeNull();
});

test("likely duplicates start ticked and only unticked IDs are sent", async () => {
  const { sent } = await mountImport();
  await toCheck();
  const card = within(region("Likely duplicates"));
  const first = card.getByRole<HTMLInputElement>("checkbox", { name: "Import Acme PLA · Red · code red1" });
  const second = card.getByRole<HTMLInputElement>("checkbox", { name: "Import Acme PLA · Red · code R2" });
  expect(first.checked).toBe(true);
  expect(second.checked).toBe(true);
  fireEvent.click(second);
  await screen.findByRole("button", { name: "Import 11 spools" });
  fireEvent.click(first);
  await screen.findByRole("button", { name: "Import 10 spools" });
  fireEvent.click(first);
  await screen.findByRole("button", { name: "Import 11 spools" });
  click("Import 11 spools");
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools"));
  expect(sent(importRequest)).toMatchObject({ skip: ["R2"] });
});

test("advancing and returning put focus on the heading", async () => {
  await mountImport();
  await toFilaments();
  const heading = screen.getByRole("heading", { level: 1, name: "Import spools" });
  expect(document.activeElement).toBe(heading);
  click("Next: places");
  expect(document.activeElement).toBe(heading);
  click("Back");
  expect(document.activeElement).toBe(heading);
});

test("equal-named reusable types are distinct options and the second survives Back", async () => {
  const sunlu = { name: "Sunlu reusable spool", empty_grams: 165 };
  const refills = [
    {
      ...sunlu,
      refills: 1,
      source_ids: ["d"],
      reusable_spools: [
        { id: "type-sunlu", ...sunlu },
        { id: "type-sunlu-2", ...sunlu },
      ],
    },
  ];
  const { sent } = await mountImport({ [previewRequest]: { body: { ...preview, refills } } });
  await toFilaments();
  expect(field("Spool type for 165 g").value).toBe("Sunlu reusable spool");
  enter("Spool type for 165 g", "Sunlu reusable spool (2)");
  click("Next: places");
  await screen.findByRole("region", { name: "Places" });
  click("Back");
  await screen.findByRole("region", { name: "Reusable spool types" });
  expect(field("Spool type for 165 g").value).toBe("Sunlu reusable spool (2)");
  click("Next: places");
  await screen.findByRole("region", { name: "Places" });
  click("Next: check");
  await screen.findByRole("button", { name: "Import 12 spools" });
  click("Import 12 spools");
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools"));
  expect(sent(importRequest)).toMatchObject({ refills: [{ empty_grams: 165, reusable_spool_id: "type-sunlu-2" }] });
});

test("clearing a new place's name leaves the file's name", async () => {
  const { sent } = await mountImport();
  await toPlaces();
  choose("Place for Garage", "new");
  fireEvent.click(await screen.findByRole("button", { name: "Rename Garage" }));
  await screen.findByRole("textbox", { name: "New name for Garage" });
  enter("New name for Garage", "Shed");
  enter("New name for Garage", "");
  click("Next: check");
  await screen.findByRole("button", { name: "Import 12 spools" });
  click("Import 12 spools");
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools"));
  expect(sent(importRequest)).toMatchObject({ places: { Garage: { create: true } } });
});

test("a refused place list can be retried; a new location can use existing storage but cannot go in an AMS", async () => {
  const { sent, route } = await mountImport({ [placesRequest]: { status: 500 } });
  await toPlaces();
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("places-unavailable");
  route(placesRequest, { body: places });
  click("Retry places");
  const garage = within(select("Place for Garage"));
  await garage.findByRole("option", { name: "Dryer" });
  expect(garage.queryByRole("option", { name: "H3C AMS 1" })).toBeNull();
  choose("Place for Garage", dryer);
  expect(screen.queryByRole("button", { name: "Rename Garage" })).toBeNull();
  click("Next: check");
  await screen.findByRole("button", { name: "Import 12 spools" });
  click("Import 12 spools");
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools"));
  expect(sent(importRequest)).toMatchObject({ places: { Garage: { place: dryer }, Attic: { not_placed: true } } });
});

test("a failed place refresh keeps a selected destination visible and warns that it may be stale", async () => {
  const { route, stream, shown } = await mountImport();
  await toPlaces();
  const garage = within(select("Place for Garage"));
  await garage.findByRole("option", { name: "Dryer" });
  choose("Place for Garage", dryer);
  await shown.updateComplete;

  route(placesRequest, { status: 503 });
  stream().open();

  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("places-stale");
  expect(garage.getByRole("option", { name: "Dryer", selected: true }).getAttribute("value")).toBe(dryer);
});
