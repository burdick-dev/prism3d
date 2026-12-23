import { afterEach, expect, test } from "bun:test";
import { fireEvent, within } from "@testing-library/dom";
import { printerFixture } from "../../../fleet-data/__tests__/printer-fixture";
import { noDetails } from "../../../fleet-data/details";
import type { PrinterError } from "../../../fleet-data/errors";
import type { Slot } from "../../../fleet-data/printers";
import { cleanCardFixtures, mount } from "./parity-fixture";

afterEach(cleanCardFixtures);

const firmware: PrinterError = {
  message: "maintenance.firmware",
  category: "maintenance",
  place: "printer",
  level: "info",
  title: "Firmware update needed",
  detail: "Check for an update.",
  code: "FIXTURE-001",
};
const reference: PrinterError = {
  message: "printer.check",
  category: "printer",
  place: "printer",
  level: "check",
  title: "Check the printer",
  detail: "Inspect the printer.",
  code: "FIXTURE-002",
  link: "https://fixture.invalid/reference",
  link_label: "Printer error-code reference",
};
const heater: PrinterError = {
  message: "temperature.heater_fault",
  category: "temperature",
  place: "heater",
  level: "stop",
  title: "Heater fault",
  detail: "Check the sensor before heating again.",
  heater: "bed",
};
const camera: PrinterError = {
  message: "monitor.unavailable",
  category: "monitor",
  place: "camera",
  level: "info",
  title: "Print monitoring is off",
  detail: "Check monitoring in printer settings.",
};
const slot: PrinterError = {
  message: "filament.unknown_spool",
  category: "filament",
  place: "slot",
  level: "info",
  title: "Couldn't read the spool",
  detail: "Set its filament by hand if it matters.",
  slot: { unit: 0, index: 1 },
};
const unit: PrinterError = {
  message: "filament.unit_fault",
  category: "filament",
  place: "unit",
  level: "check",
  title: "Filament unit problem",
  detail: "Check the filament unit.",
  unit: 0,
};
const door: PrinterError = {
  message: "enclosure.door_open",
  category: "enclosure",
  place: "door",
  level: "check",
  title: "Door open",
  detail: "Check the door.",
};

test("only printer-wide messages appear in the expanded card's Notices with their maker reference", async () => {
  const view = mount(printerFixture({ bed_temp: 24, errors: [reference, firmware, heater] }));
  await view.click("2 notices from the printer");
  const panel = within(await view.screen.findByRole("dialog", { name: "Notices" }));
  expect(panel.getAllByRole("region").map((region) => region.getAttribute("aria-label"))).toEqual([
    "Check the printer",
    "Firmware update needed",
  ]);
  expect(
    within(panel.getByRole("region", { name: "Check the printer" }))
      .getByRole("link", { name: "Printer error-code reference" })
      .getAttribute("href"),
  ).toBe(reference.link ?? null);
  expect(within(panel.getByRole("region", { name: "Firmware update needed" })).queryByRole("link")).toBeNull();
});

test("known part messages surface in Notices when Compact hides the parts", async () => {
  const view = mount(printerFixture({ bed_temp: 24, errors: [heater] }), { layout: "compact", expanded: false });
  await view.click("1 notice from the printer");
  const panel = within(await view.screen.findByRole("dialog", { name: "Notices" }));
  expect(panel.getByRole("region", { name: "Heater fault" })).not.toBeNull();
  view.card.expanded = true;
  await view.card.updateComplete;
  expect(view.screen.queryByRole("button", { name: "1 notice from the printer" })).toBeNull();
});

const empty: Slot[] = [{ unit: 0, index: 1, loaded: false, material: null, color: null }];
test.each([
  { notice: camera, input: {} },
  { notice: heater, input: {} },
  { notice: unit, input: {} },
  { notice: slot, input: { slots: empty } },
])("a notice about an unavailable part is not lost", async ({ notice, input }) => {
  const view = mount(printerFixture({ ...input, errors: [notice] }));
  await view.click("1 notice from the printer");
  expect(await view.screen.findByRole("region", { name: notice.title })).not.toBeNull();
});

test("Escape dismisses the Notices panel and returns focus to its chip", async () => {
  const view = mount(printerFixture({ errors: [firmware] }));
  const chip = await view.click("1 notice from the printer");
  const panel = await view.screen.findByRole("dialog", { name: "Notices" });
  expect(view.doc.activeElement).toBe(panel);
  fireEvent.keyDown(panel, { key: "Escape" });
  await view.card.updateComplete;
  expect(view.screen.queryByRole("dialog", { name: "Notices" })).toBeNull();
  expect(view.doc.activeElement).toBe(chip);
});

test("a collapsed card shows the open door but hides an ordinary Wi-Fi reading", async () => {
  const view = mount(printerFixture({ errors: [door], details: { ...noDetails, wifi_dbm: -42, door_open: true } }), {
    expanded: false,
  });
  const facts = within(await view.screen.findByRole("list", { name: "Printer facts" }));
  expect(facts.getByRole("listitem", { name: "Door open" })).not.toBeNull();
  expect(facts.queryByRole("listitem", { name: "Wi-Fi signal −42 dBm" })).toBeNull();
});
