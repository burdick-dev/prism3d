import { afterEach, describe, expect, jest, test } from "bun:test";
import { fireEvent, screen, within } from "@testing-library/dom";
import type { PrinterError } from "../../../fleet-data/errors";
import type { Slot } from "../../../fleet-data/printers";
import { ams, clean, fixture, guest, openTile, panel, printer, slot } from "./fixture";

afterEach(clean);

const cobalt: Slot = {
  ...slot,
  index: 1,
  color: "#0056B8",
  remaining: 94,
  filament: {
    name: "PLA Basic",
    color_name: "Cobalt Blue",
    id: "GFA00",
    nozzle_min: 190,
    nozzle_max: 230,
    k: 0.02,
    brand: "Bambu Lab",
    cataloged: true,
  },
};
const name = "Filament in Slot 1 · AMS 1";
const details = () => screen.queryByRole("region", { name });

function card(slots: Slot[], access = guest) {
  return fixture({ session: access }).mount(printer({ slots, details: ams }));
}

describe("the focused or hovered slot", () => {
  test("opens on hover with the color, brand, readings, source, and a spoken summary", async () => {
    const element = card([cobalt]);
    const tile = await screen.findByRole("button", { name: /PLA/ });
    expect(details()).toBeNull();
    fireEvent.mouseEnter(tile);
    await element.updateComplete;
    const open = panel(name);
    expect(open.getByRole("heading", { name: "Cobalt Blue", level: 4 })).toBe(open.getByRole("heading"));
    expect(open.getByText("Bambu Lab").textContent).toBe("Bambu Lab");
    expect(open.getByText("190–230°").tagName).toBe("DD");
    expect(open.getByText("0.020").tagName).toBe("DD");
    expect(open.getByRole("link", { name: "Open Filament Database" }).getAttribute("href")).toBe(
      "https://openfilamentdatabase.org",
    );
    expect(screen.getByText("Cobalt Blue, PLA Basic, Bambu Lab, 94% left").getAttribute("aria-live")).toBe("polite");
  });

  test("opens from the keyboard and leaves focus on the slot after Escape", async () => {
    const element = card([cobalt]);
    const tile = await screen.findByRole("button", { name: /PLA/ });
    tile.focus();
    await element.updateComplete;
    expect(tile.getAttribute("aria-expanded")).toBe("true");
    fireEvent.keyDown(tile, { key: "Escape" });
    await element.updateComplete;
    expect(details()).toBeNull();
    expect(tile.getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(tile);
  });

  test("Escape closes a panel opened only by hover and returns from its link to the tile", async () => {
    const element = card([cobalt]);
    const tile = await screen.findByRole("button", { name: /PLA/ });
    fireEvent.mouseEnter(tile);
    await element.updateComplete;
    fireEvent.keyDown(document.body, { key: "Escape" });
    await element.updateComplete;
    expect(details()).toBeNull();
    fireEvent.click(tile);
    const link = await screen.findByRole("link", { name: "Open Filament Database" });
    link.focus();
    fireEvent.keyDown(link, { key: "Escape" });
    await element.updateComplete;
    expect(details()).toBeNull();
    expect(document.activeElement).toBe(tile);
  });

  test("bridges the pointer gap, then closes a moment after the pointer moves away", async () => {
    const element = card([cobalt]);
    const tile = await screen.findByRole("button", { name: /PLA/ });
    jest.useFakeTimers();
    try {
      fireEvent.mouseEnter(tile);
      await element.updateComplete;
      const link = screen.getByRole("link", { name: "Open Filament Database" });
      fireEvent.mouseOver(link);
      jest.advanceTimersByTime(1000);
      expect(tile.getAttribute("aria-expanded")).toBe("true");
      fireEvent.mouseOver(screen.getByRole("heading", { name: "Filament" }));
      jest.advanceTimersByTime(100);
      expect(tile.getAttribute("aria-expanded")).toBe("true");
      jest.advanceTimersByTime(100);
      await element.updateComplete;
      expect(details()).toBeNull();
    } finally {
      jest.useRealTimers();
    }
  });

  test("leaves out the catalog source when it did not describe the filament", async () => {
    card([{ ...cobalt, filament: cobalt.filament && { ...cobalt.filament, cataloged: false } }]);
    await openTile();
    expect((await screen.findByRole("region", { name })).querySelector("a")).toBeNull();
  });

  test("shows empty slots without a detail trigger", async () => {
    card([{ ...cobalt, loaded: false, material: null, color: null, remaining: 0 }]);
    expect((await screen.findByText("Empty")).tagName).toBe("STRONG");
    expect(screen.queryByRole("button")).toBeNull();
  });
});

const slotError: PrinterError = {
  message: "filament.unknown_spool",
  category: "filament",
  place: "slot",
  level: "info",
  title: "Couldn't read the spool",
  detail: "Set its filament by hand if it matters.",
  slot: { unit: 0, index: 1 },
  code: "0700",
  link: "https://example.test/support",
  link_label: "Maker's guide",
};
const unitError: PrinterError = {
  message: "filament.unit_fault",
  category: "filament",
  place: "unit",
  level: "check",
  title: "Filament unit problem",
  detail: "Check the unit.",
  unit: 0,
};

test("groups readings by unit and shows its warning, slot warnings, and external readings in order", async () => {
  const outer: Slot = { index: 1, external: true, loaded: true, color: null, material: "PETG" };
  fixture().mount(printer({ slots: [cobalt, outer], details: ams, errors: [slotError, unitError] }));
  const unit = within(await screen.findByRole("region", { name: "AMS 1" }));
  expect(unit.getByText("Humidity 34%").className).toBe("printers-filament-sr");
  expect(unit.getByText("Temperature 21.9°").className).toBe("printers-filament-sr");
  const warning = within(unit.getByRole("region", { name: "Filament unit problem" }));
  expect(warning.getByText("Check the unit.").tagName).toBe("P");
  const tile = unit.getByRole("button", { name: /1 Info: Couldn't read the spool PLA 94% left/ });
  fireEvent.click(tile);
  const open = within(await unit.findByRole("region", { name }));
  expect(open.getByRole("region", { name: "Couldn't read the spool" })).toBe(open.getByRole("region"));
  expect(open.getByRole("link", { name: /Maker's guide/ }).getAttribute("href")).toBe("https://example.test/support");
  expect(
    within(screen.getByRole("region", { name: "External" })).getByRole("button", { name: "Ext 1 PETG" }),
  ).toBeDefined();
});

test("a reported runout only shows the named slot empty, and closes its details", async () => {
  const petg = { ...slot, material: "PETG" };
  const report = printer({ slots: [cobalt, petg], details: ams });
  const element = fixture().mount(report);
  await openTile(/PETG/);
  const ranOut: PrinterError = {
    ...slotError,
    message: "filament.ran_out",
    place: "job",
    slot: { unit: 0, index: 3 },
  };
  element.printer = { ...report, errors: [ranOut] };
  await element.updateComplete;
  const unit = within(screen.getByRole("region", { name: "AMS 1" }));
  expect(unit.getByText(", ran out").parentElement?.textContent).toBe("Empty, ran out");
  expect(unit.queryByRole("button", { name: /PETG/ })).toBeNull();
  expect(unit.getByRole("button", { name: /PLA/ }).getAttribute("aria-expanded")).toBe("false");
  element.printer = { ...report, errors: [{ ...ranOut, slot: undefined }] };
  await element.updateComplete;
  expect(unit.getByRole("button", { name: /PETG/ }).getAttribute("aria-expanded")).toBe("false");
});

test("shows all external positions, including the empty one, under one caption", async () => {
  const external = (index: number, loaded: boolean): Slot => ({
    index,
    loaded,
    external: true,
    material: loaded ? "PLA" : null,
    color: null,
    holder: `external:${index}`,
  });
  const element = fixture().mount(printer({ slots: [external(1, true), external(2, false), external(3, true)] }));
  const region = within(await screen.findByRole("region", { name: "External" }));
  expect(region.getAllByText(/^Ext \d$/).map((label) => label.textContent)).toEqual(["Ext 1", "Ext 2", "Ext 3"]);
  expect(region.getAllByRole("button")).toHaveLength(2);
  expect(region.getByText("External spools").tagName).toBe("P");
  element.printer = printer({ slots: [external(1, true)] });
  await element.updateComplete;
  expect(region.getByText("External spool").tagName).toBe("P");
});
