import { describe, expect, mock, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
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

describe("the temperature setter, more", () => {
  test("gives focus back to the tile on Escape and after a choice", async () => {
    const user = userEvent.setup();
    card(h2c());
    const right = screen.getByRole("button", { name: /^Right/ });
    await user.click(right);
    await user.keyboard("{Escape}");
    expect(document.activeElement).toBe(right);
    await user.click(right);
    await user.click(screen.getByRole("button", { name: "210°" }));
    expect(document.activeElement).toBe(right);
  });

  test("shows the nozzle's details for touch screens, where pressing opened the setter", async () => {
    const user = userEvent.setup();
    card(h2c());
    await user.click(screen.getByRole("button", { name: /^Right/ }));
    const shown = within(setter("Set right nozzle temperature") as HTMLElement);
    await user.click(shown.getByText("Details"));
    expect(shown.getByText("Hardened steel")).toBeTruthy();
  });

  test("each heater gets a fresh setter, and a late answer cannot close a newer one", async () => {
    const user = userEvent.setup();
    let answer: (outcome: Outcome) => void = () => {};
    const onSetTemperature = mock(
      (_heater: string, _target: number) => new Promise<Outcome>((done) => (answer = done)),
    );
    const actions = { busy: false, onEdit() {}, onRemove() {}, onControl() {}, onStop() {}, onSetTemperature };
    render(<PrinterCard printer={h2c()} actions={actions} />);
    await user.click(screen.getByRole("button", { name: /^Right/ }));
    await user.click(screen.getByRole("button", { name: "210°" }));
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: /^Left/ }));
    await act(async () => answer({ ok: true }));
    const left = within(setter("Set left nozzle temperature") as HTMLElement);
    expect(left.getByRole("button", { name: "Off" }).hasAttribute("disabled")).toBe(false);
  });

  test("follows the live reading, shows a set target on the tile, and leaves an unreported target out", () => {
    const set = mock(async () => ({ ok: true }) as Outcome);
    const actions = { busy: false, onEdit() {}, onRemove() {}, onControl() {}, onStop() {}, onSetTemperature: set };
    const { rerender } = render(<PrinterCard printer={h2c()} actions={actions} />);
    act(() => screen.getByRole("button", { name: /^Bed/ }).click());
    expect(within(setter("Set bed temperature") as HTMLElement).getByText("21°")).toBeTruthy();
    expect(setter("Set bed temperature")?.textContent).not.toContain("→");
    rerender(<PrinterCard printer={h2c({ bed_temp: 48 })} actions={actions} />);
    expect(within(setter("Set bed temperature") as HTMLElement).getByText("48°")).toBeTruthy();
    const heating = h2c({
      toolheads: [{ label: "Right", temperature: 120, target: 220, active: true, nozzle: nozzle("GFA00") }],
    });
    rerender(<PrinterCard printer={heating} actions={actions} />);
    expect(screen.getByText("→ 220°")).toBeTruthy();
  });

  test("an unknown job state opens no setter", async () => {
    const user = userEvent.setup();
    card(h2c({ job_state: null }));
    await user.click(screen.getByRole("button", { name: /^Right/ }));
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

test("switching to another heater with the keyboard starts its setter afresh", async () => {
  const user = userEvent.setup();
  card(h2c(), { ok: false, notice: notices.outOfRange });
  await user.click(screen.getByRole("button", { name: /^Right/ }));
  await user.click(screen.getByRole("button", { name: "230°" }));
  expect(screen.getByRole("alert")).toBeTruthy();
  act(() => screen.getByRole("button", { name: /^Left/ }).focus());
  await user.keyboard("{Enter}");
  const left = within(setter("Set left nozzle temperature") as HTMLElement);
  expect(left.queryByRole("alert")).toBeNull();
});

describe("where the setter opens", () => {
  /** The tile a setter opened beside: the button sharing its anchor. */
  const besideTile = (dialog: HTMLElement) => dialog.parentElement?.querySelector("button")?.textContent;

  test("beside the tile that was pressed, and moves with the next one", async () => {
    const user = userEvent.setup();
    card(h2c());
    await user.click(screen.getByRole("button", { name: /^Left/ }));
    expect(besideTile(screen.getByRole("dialog"))).toMatch(/^Left/);
    act(() => screen.getByRole("button", { name: /^Bed/ }).focus());
    await user.keyboard("{Enter}");
    expect(besideTile(screen.getByRole("dialog"))).toMatch(/^Bed/);
  });

  test("above its tile when there is no room below", async () => {
    const measure = HTMLElement.prototype.getBoundingClientRect;
    HTMLElement.prototype.getBoundingClientRect = function () {
      return this.classList.contains("setter")
        ? ({
            left: 20,
            right: 300,
            top: window.innerHeight - 40,
            bottom: window.innerHeight + 200,
            width: 280,
            height: 240,
          } as DOMRect)
        : measure.call(this);
    };
    try {
      const user = userEvent.setup();
      card(h2c());
      await user.click(screen.getByRole("button", { name: /^Right/ }));
      expect(screen.getByRole("dialog").classList.contains("above")).toBe(true);
    } finally {
      HTMLElement.prototype.getBoundingClientRect = measure;
    }
  });
});
