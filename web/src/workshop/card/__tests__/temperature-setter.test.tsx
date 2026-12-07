import { describe, expect, mock, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { printer } from "../../__tests__/fixtures";
import type { NozzleInfo } from "../../data/details";
import type { Printer, Slot } from "../../data/printers";
import { notices, type Outcome } from "../../data/requests";
import { PrinterCard } from "../printer-card";

const nozzle = (filament_id: string | null): NozzleInfo => ({
  diameter: 0.4,
  material: "Hardened steel",
  flow: null,
  wear: null,
  max_temp: null,
  serial: null,
  filament: null,
  filament_id,
  filament_color: null,
});
const pla: Slot = {
  index: 1,
  loaded: true,
  material: "PLA",
  color: "#1F4FBF",
  filament: { name: "PLA Basic", color_name: null, id: "GFA00", nozzle_min: 190, nozzle_max: 230, k: null },
};

function h2c(overrides: Partial<Printer> = {}) {
  return printer({
    name: "h2c",
    job_state: "standby",
    bed_temp: 21,
    slots: [pla],
    toolheads: [
      { label: "Left", temperature: 23, target: 0, active: false, nozzle: nozzle(null) },
      { label: "Right", temperature: 28, target: 0, active: true, nozzle: nozzle("GFA00") },
    ],
    settable: ["Left", "Right", "bed"],
    ...overrides,
  });
}

function card(shown: Printer, answer: Outcome = { ok: true }) {
  const onSetTemperature = mock(async (_heater: string, _target: number) => answer);
  const actions = { busy: false, onEdit() {}, onRemove() {}, onControl() {}, onStop() {}, onSetTemperature };
  render(<PrinterCard printer={shown} actions={actions} />);
  return onSetTemperature;
}

const setter = (name: string) => screen.queryByRole("dialog", { name });

describe("setting a temperature", () => {
  test("pressing a nozzle opens its setter with presets from the filament it holds", async () => {
    const user = userEvent.setup();
    const set = card(h2c());
    await user.click(screen.getByRole("button", { name: /^Right/ }));
    const shown = within(setter("Set right nozzle temperature") as HTMLElement);
    expect(shown.getAllByRole("button").map((button) => button.textContent)).toEqual([
      "Off",
      "190°",
      "210°",
      "230°",
      "Set",
    ]);
    expect(shown.getByText("PLA Basic · range 190–230°")).toBeTruthy();
    await user.click(shown.getByRole("button", { name: "210°" }));
    expect(set).toHaveBeenCalledWith("Right", 210);
    expect(setter("Set right nozzle temperature")).toBeNull();
  });

  test("a custom value is sent as whole degrees", async () => {
    const user = userEvent.setup();
    const set = card(h2c());
    await user.click(screen.getByRole("button", { name: /^Left/ }));
    const shown = within(setter("Set left nozzle temperature") as HTMLElement);
    await user.type(shown.getByLabelText("Custom temperature in degrees"), "204.6");
    await user.click(shown.getByRole("button", { name: "Set" }));
    expect(set).toHaveBeenCalledWith("Left", 205);
  });

  test("a refusal stays open and says why, and Escape closes it without sending", async () => {
    const user = userEvent.setup();
    const set = card(h2c(), { ok: false, notice: notices.outOfRange });
    await user.click(screen.getByRole("button", { name: /^Right/ }));
    await user.click(screen.getByRole("button", { name: "230°" }));
    expect(within(setter("Set right nozzle temperature") as HTMLElement).getByRole("alert").textContent).toBe(
      notices.outOfRange,
    );
    await user.keyboard("{Escape}");
    expect(setter("Set right nozzle temperature")).toBeNull();
    expect(set).toHaveBeenCalledTimes(1);
  });

  test("the bed is pressed like a nozzle, with fixed presets when no range is known", async () => {
    const user = userEvent.setup();
    card(h2c({ slots: [] }));
    await user.click(screen.getByRole("button", { name: /^Bed/ }));
    const shown = within(setter("Set bed temperature") as HTMLElement);
    expect(shown.getByRole("button", { name: "75°" })).toBeTruthy();
  });

  test("while printing, pressing shows the details, which say temperatures wait for idle", async () => {
    const user = userEvent.setup();
    card(h2c({ job_state: "printing" }));
    await user.click(screen.getByRole("button", { name: /^Right/ }));
    expect(setter("Set right nozzle temperature")).toBeNull();
    expect(screen.getByText(notices.idleOnly)).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^Bed/ })).toBeNull();
  });

  test("a heater the printer cannot set shows its details only", async () => {
    const user = userEvent.setup();
    card(h2c({ settable: [] }));
    await user.click(screen.getByRole("button", { name: /^Right/ }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByRole("region", { name: "Nozzle Right" })).toBeTruthy();
  });
});
