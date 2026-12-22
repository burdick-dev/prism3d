import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import { history, printer } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import type { PrinterError } from "../../data/errors";
import type { Printer, Slot } from "../../data/printers";
import { notices } from "../../data/requests";
import { PrinterCard } from "../printer-card";

/** One of Prism3D's messages, as the service sends it. */
const message = (fields: Partial<PrinterError> & Pick<PrinterError, "message" | "place" | "title">): PrinterError => ({
  category: nth(fields.message.split("."), 0),
  level: "check",
  detail: "What to do.",
  ...fields,
});

const unreadSpool = message({
  message: "filament.unknown_spool",
  place: "slot",
  level: "info",
  title: "Couldn't read the spool",
  detail: "The printer couldn't identify a spool. Set its filament by hand if it matters.",
  code: "HMS 0700-2200-0002-0081",
  link: "https://e.bambulab.com/index.php?e=0700220000020081&s=device_hms&lang=en",
  slot: { unit: 0, index: 3 },
  unit: 0,
});
const unitFault = message({
  message: "filament.unit_fault",
  place: "unit",
  title: "Filament unit problem",
  code: "HMS 0700-0100-0001-0003",
  unit: 0,
});
const heaterFault = message({
  message: "temperature.heater_fault",
  place: "heater",
  level: "stop",
  title: "Heater fault",
  detail: "A heater or its sensor isn't working. Check it before printing again.",
  heater: "bed",
});
const firmware = message({
  message: "maintenance.firmware",
  place: "printer",
  level: "info",
  title: "Firmware update needed",
});
const unknown = message({ message: "printer.message", place: "printer", title: "Printer message" });
const tooHot = message({ message: "temperature.cooling", place: "job", level: "act", title: "Too hot to start" });
const monitoringOff = message({
  message: "monitor.unavailable",
  place: "camera",
  level: "info",
  title: "Print monitoring is off",
});

const pla = (index: number): Slot => ({ index, loaded: true, material: "PLA", color: "#202020", unit: 0 });
const ams = { ...noDetails, units: [{ name: "AMS 1", humidity: 18, temperature: 27 }], wifi_dbm: -48 };

function card(errors: PrinterError[], overrides: Partial<Printer> = {}) {
  fakeApi({ "GET /api/printers/1/history": { body: history() } });
  const sent: [string, number][] = [];
  const actions = {
    busy: false,
    onEdit() {},
    onRemove() {},
    onControl() {},
    onStop() {},
    onSetTemperature: async (heater: string, target: number) => {
      sent.push([heater, target]);
      return { ok: true as const };
    },
  };
  const shown = printer({
    job_state: "standby",
    bed_temp: 24,
    settable: ["bed"],
    slots: [pla(1), pla(2), pla(3)],
    details: ams,
    errors,
    ...overrides,
  });
  const { rerender } = render(<PrinterCard printer={shown} actions={actions} />);
  /** The printer reports `raised` on its next poll. */
  const raise = (raised: PrinterError[]) =>
    rerender(<PrinterCard printer={{ ...shown, errors: raised }} actions={actions} />);
  return { sent, raise };
}

/** Opens a heater's tile and its Set temperature, and returns the form. */
async function setter(user: ReturnType<typeof userEvent.setup>, tile: RegExp, name: string) {
  await user.click(screen.getByRole("button", { name: tile }));
  const panel = within(screen.getByRole("dialog", { name }));
  await user.click(panel.getByText("Details and Set temperature"));
  return within(panel.getByRole("form", { name: "Set temperature" }));
}

const noticesChip = () => screen.queryByRole("button", { name: /notices? from the printer/ });

describe("a printer's messages on the part of the card they are about", () => {
  test("a spool that couldn't be read marks its slot, whose details say what is wrong", async () => {
    const user = userEvent.setup();
    card([unreadSpool]);
    const slot = screen.getByRole("button", { name: /Info: Couldn't read the spool/ });
    expect(slot.textContent).toContain("3");
    await user.click(slot);
    const said = screen.getByRole("region", { name: "Couldn't read the spool" });
    expect(within(said).getByText("Info")).toBeTruthy();
    expect(
      within(said)
        .getByRole("link", { name: /HMS 0700-2200-0002-0081/ })
        .getAttribute("href"),
    ).toBe(unreadSpool.link as string);
    expect(noticesChip()).toBeNull();
  });

  test("a unit problem shows in the unit, under its name", () => {
    card([unitFault]);
    const unit = screen.getByRole("region", { name: "AMS 1" });
    expect(within(unit).getByText("Check: Filament unit problem")).toBeTruthy();
    const said = within(unit).getByRole("region", { name: "Filament unit problem" });
    expect(within(said).getByText("HMS 0700-0100-0001-0003")).toBeTruthy();
    expect(noticesChip()).toBeNull();
  });

  test("messages about the whole printer are counted on the notices chip, which lists them", async () => {
    const user = userEvent.setup();
    card([unknown, firmware, unitFault]);
    const chip = noticesChip() as HTMLElement;
    expect(chip.getAttribute("aria-label")).toBe("2 notices from the printer");
    await user.click(chip);
    const list = within(screen.getByRole("dialog", { name: "Notices" }));
    expect(list.getAllByRole("region").map((region) => region.getAttribute("aria-label"))).toEqual([
      "Printer message",
      "Firmware update needed",
    ]);
    await user.click(list.getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog", { name: "Notices" })).toBeNull();
  });

  test("a camera message is a notice on a printer whose card shows no camera", () => {
    card([monitoringOff]);
    expect(noticesChip()?.getAttribute("aria-label")).toBe("1 notice from the printer");
  });

  test("a message about a slot, unit, or heater the card doesn't show is a notice instead", () => {
    const elsewhere = { ...unreadSpool, slot: { unit: 1, index: 1 }, unit: 1 };
    const chamber = { ...heaterFault, heater: "chamber" };
    card([elsewhere, chamber, unitFault], { slots: [] });
    expect(noticesChip()?.getAttribute("aria-label")).toBe("3 notices from the printer");
  });

  test("a message about an empty slot, which has no details to open, is a notice too", () => {
    const empty: Slot = { index: 3, loaded: false, material: null, color: null, unit: 0 };
    card([unreadSpool], { slots: [pla(1), pla(2), empty] });
    expect(noticesChip()?.getAttribute("aria-label")).toBe("1 notice from the printer");
  });

  test("a job message shows nothing on an idle printer with no job", () => {
    card([tooHot]);
    expect(screen.queryByText(/Too hot to start/)).toBeNull();
    expect(noticesChip()).toBeNull();
  });

  test("with a job, the panel shows the job's message and not one about another part", () => {
    card([heaterFault, tooHot], { job_state: "paused", job_name: "bracket.gcode", job_progress: 0.1 });
    const panel = screen.getByRole("region", { name: "Too hot to start" });
    expect(within(panel).getByText("Act")).toBeTruthy();
    expect(screen.queryAllByRole("region", { name: "Heater fault" })).toHaveLength(0);
  });
});

describe("a heater with a fault can only be turned off", () => {
  test("a heater fault shows on its tile while idle, and its panel offers Off alone", async () => {
    const user = userEvent.setup();
    const nozzle = { label: "T1", temperature: 180, target: 220, active: false };
    const { sent } = card([{ ...heaterFault, heater: "T1" }], { toolheads: [nozzle], settable: ["T1", "bed"] });
    const tile = screen.getByRole("button", { name: /^Nozzle/ });
    expect(within(tile).getByText("Heater fault")).toBeTruthy();
    await user.click(tile);
    const panel = within(screen.getByRole("dialog", { name: "Nozzle" }));
    expect(panel.getByRole("region", { name: "Heater fault" })).toBeTruthy();
    await user.click(panel.getByText("Details and Set temperature"));
    const form = within(panel.getByRole("form", { name: "Set temperature" }));
    expect(form.getByText(notices.heaterFault)).toBeTruthy();
    expect(form.queryByRole("button", { name: /PLA|PETG|ABS/ })).toBeNull();
    expect(form.getByRole("button", { name: "Off" }).getAttribute("aria-pressed")).toBe("true");
    expect(form.queryByRole("spinbutton")).toBeNull();
    await user.click(form.getByRole("button", { name: "Turn off" }));
    expect(sent).toEqual([["T1", 0]]);
    expect(noticesChip()).toBeNull();
  });

  test("a bed with a fault can be turned off, though the card doesn't know its target", async () => {
    const user = userEvent.setup();
    const { sent } = card([heaterFault]);
    const form = await setter(user, /^Bed/, "Bed");
    expect(form.getByRole("button", { name: "Off" }).getAttribute("aria-pressed")).toBe("true");
    await user.click(form.getByRole("button", { name: "Turn off" }));
    expect(sent).toEqual([["bed", 0]]);
  });

  test("a fault raised while a heater's setter is open drops what was picked and offers Off", async () => {
    const user = userEvent.setup();
    const nozzle = { label: "T1", temperature: 30, target: 0, active: false };
    const { sent, raise } = card([], { toolheads: [nozzle], settable: ["T1", "bed"] });
    const form = await setter(user, /^Nozzle/, "Nozzle");
    await user.click(form.getByRole("button", { name: /PETG/ }));
    expect(form.getByRole("button", { name: /^Heat to/ })).toBeTruthy();
    raise([{ ...heaterFault, heater: "T1" }]);
    const faulted = within(screen.getByRole("form", { name: "Set temperature" }));
    expect(faulted.queryByRole("button", { name: /^Heat to/ })).toBeNull();
    expect(faulted.getByRole("button", { name: "Off" }).getAttribute("aria-pressed")).toBe("true");
    await user.click(faulted.getByRole("button", { name: "Turn off" }));
    expect(sent).toEqual([["T1", 0]]);
  });

  test("a pick dropped for a fault doesn't come back when the fault clears", async () => {
    const user = userEvent.setup();
    const nozzle = { label: "T1", temperature: 30, target: 0, active: false };
    const { raise } = card([], { toolheads: [nozzle], settable: ["T1", "bed"] });
    const form = await setter(user, /^Nozzle/, "Nozzle");
    await user.click(form.getByRole("button", { name: /PETG/ }));
    raise([{ ...heaterFault, heater: "T1" }]);
    raise([]);
    const cleared = within(screen.getByRole("form", { name: "Set temperature" }));
    expect(cleared.getByRole("button", { name: /PETG/ }).getAttribute("aria-pressed")).toBe("false");
    expect(cleared.queryByRole("button", { name: /^Heat to/ })).toBeNull();
  });
});
