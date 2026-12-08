import { describe, expect, mock, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { printer } from "../../__tests__/fixtures";
import { type Details, noDetails } from "../../data/details";
import type { Printer } from "../../data/printers";
import { notices, type Outcome } from "../../data/requests";
import { PrinterCard } from "../printer-card";

/** An H2C printing, with two fans a person sets, the firmware's heatbreak fan, and an air duct. */
const details: Details = {
  ...noDetails,
  fans: [
    { label: "Part", percent: 0, id: "1" },
    { label: "Auxiliary", percent: 40, id: "2" },
    { label: "Heatbreak", percent: 100 },
  ],
  air_duct: { mode: 0, modes: [0, 1] },
};

const h2c = (overrides: Partial<Printer> = {}) =>
  printer({ name: "H2C", job_state: "printing", details, ...overrides });

function card(shown: Printer, answer: Outcome = { ok: true }) {
  const onSetFan = mock(async (_fan: string, _percent: number) => answer);
  const onSetAirDuct = mock(async (_mode: number) => answer);
  const actions = { busy: false, onEdit() {}, onRemove() {}, onControl() {}, onStop() {}, onSetFan, onSetAirDuct };
  render(<PrinterCard printer={shown} actions={actions} />);
  return { onSetFan, onSetAirDuct };
}

const setter = (name: string) => screen.queryByRole("dialog", { name });

describe("setting a fan's speed", () => {
  test("pressing a fan opens its setter while printing, and choosing sends and closes it", async () => {
    const user = userEvent.setup();
    const { onSetFan } = card(h2c());
    await user.click(screen.getByRole("button", { name: /^Part/ }));
    const shown = within(setter("Set part fan speed") as HTMLElement);
    expect(shown.getAllByRole("button").map((button) => button.textContent)).toEqual([
      "Off",
      "50%",
      "75%",
      "100%",
      "Set",
    ]);
    expect(shown.getByText("The slicer may change this again at the next layer.")).toBeTruthy();
    await user.click(shown.getByRole("button", { name: "75%" }));
    expect(onSetFan).toHaveBeenCalledWith("1", 75);
    expect(setter("Set part fan speed")).toBeNull();
  });

  test("a custom speed is sent as a whole percent", async () => {
    const user = userEvent.setup();
    const { onSetFan } = card(h2c());
    await user.click(screen.getByRole("button", { name: /^Auxiliary/ }));
    const shown = within(setter("Set auxiliary fan speed") as HTMLElement);
    await user.type(shown.getByLabelText("Custom fan speed in percent"), "33.4");
    await user.click(shown.getByRole("button", { name: "Set" }));
    expect(onSetFan).toHaveBeenCalledWith("2", 33);
  });

  test("a refusal stays in the setter and says why", async () => {
    const user = userEvent.setup();
    card(h2c(), { ok: false, notice: notices.noFan("H2C") });
    await user.click(screen.getByRole("button", { name: /^Part/ }));
    await user.click(screen.getByRole("button", { name: "Off" }));
    const shown = within(setter("Set part fan speed") as HTMLElement);
    expect(shown.getByRole("alert").textContent).toBe(notices.noFan("H2C"));
  });

  test("a fan the firmware runs is shown but does not open", () => {
    card(h2c());
    expect(screen.getByText("Heatbreak")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^Heatbreak/ })).toBeNull();
  });

  test("a card without controls shows fans that do not open", () => {
    render(<PrinterCard printer={h2c()} />);
    expect(screen.getByText("Part")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^Part/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /^Air duct/ })).toBeNull();
  });
});

describe("the air duct", () => {
  test("shows its mode, and switches to another while the printer is idle", async () => {
    const user = userEvent.setup();
    const { onSetAirDuct } = card(h2c({ job_state: "standby" }));
    await user.click(screen.getByRole("button", { name: "Air duct: Cooling" }));
    const menu = within(screen.getByRole("list", { name: "Air duct mode" }));
    expect(menu.getByRole("button", { name: /^Cooling/ }).getAttribute("aria-pressed")).toBe("true");
    await user.click(menu.getByRole("button", { name: /^Heating/ }));
    expect(onSetAirDuct).toHaveBeenCalledWith(1);
    expect(screen.queryByRole("list", { name: "Air duct mode" })).toBeNull();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Air duct: Cooling" }));
  });

  test("choosing the current mode sends nothing", async () => {
    const user = userEvent.setup();
    const { onSetAirDuct } = card(h2c({ job_state: "standby" }));
    await user.click(screen.getByRole("button", { name: "Air duct: Cooling" }));
    await user.click(screen.getByRole("button", { name: /^Cooling/ }));
    expect(onSetAirDuct).not.toHaveBeenCalled();
  });

  test("while printing it says the mode can be switched when idle, and offers none", async () => {
    const user = userEvent.setup();
    card(h2c());
    await user.click(screen.getByRole("button", { name: "Air duct: Cooling" }));
    expect(screen.getByText(notices.airDuctIdleOnly)).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^Heating/ })).toBeNull();
  });

  test("a refusal shows under it, and Escape closes the menu", async () => {
    const user = userEvent.setup();
    card(h2c({ job_state: "standby" }), { ok: false, notice: notices.airDuctIdleOnly });
    await user.click(screen.getByRole("button", { name: "Air duct: Cooling" }));
    await user.click(screen.getByRole("button", { name: /^Heating/ }));
    expect(screen.getByRole("alert").textContent).toBe(notices.airDuctIdleOnly);
    await user.click(screen.getByRole("button", { name: "Air duct: Cooling" }));
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("list", { name: "Air duct mode" })).toBeNull();
  });

  test("a printer without an air duct shows no control", () => {
    card(h2c({ details: { ...details, air_duct: null } }));
    expect(screen.queryByRole("button", { name: /^Air duct/ })).toBeNull();
  });
});
