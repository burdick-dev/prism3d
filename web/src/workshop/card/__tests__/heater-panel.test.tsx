import { describe, expect, mock, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import { history, printer, x1cModel } from "../../__tests__/fixtures";
import { type NozzleInfo, noDetails } from "../../data/details";
import { setAirDuct, setTemperature } from "../../data/printer-api";
import type { Printer, Slot } from "../../data/printers";
import { notices, type Outcome } from "../../data/requests";
import { PrinterCard } from "../printer-card";
import { Temperatures } from "../temperatures";

const nozzle = (filament_id: string | null): NozzleInfo => ({
  diameter: 0.4,
  material: "Hardened steel",
  flow: "High flow",
  wear: null,
  max_temp: null,
  serial: null,
  filament: null,
  filament_id,
  filament_color: null,
});
const abs: Slot = {
  index: 1,
  loaded: true,
  material: "ABS",
  color: "#1A1A1C",
  filament: { name: "Bambu ABS", color_name: "Black", id: "GFB00", nozzle_min: 240, nozzle_max: 270, k: null },
};

function h2c(overrides: Partial<Printer> = {}) {
  return printer({
    name: "h2c",
    job_state: "standby",
    bed_temp: 21,
    slots: [abs],
    toolheads: [
      { label: "Left", temperature: 220, target: 220, active: true, nozzle: nozzle(null) },
      { label: "Right", temperature: 38, target: 0, active: false, nozzle: nozzle("GFB00") },
    ],
    settable: ["Left", "Right", "bed"],
    ...overrides,
  });
}

function card(shown: Printer, answer: Outcome | (() => Promise<Outcome>) = { ok: true }) {
  fakeApi({ "GET /api/printers/1/history": { body: history() } });
  const onSetTemperature = mock((_heater: string, _target: number) =>
    typeof answer === "function" ? answer() : Promise.resolve(answer),
  );
  const actions = { busy: false, onEdit() {}, onRemove() {}, onControl() {}, onStop() {}, onSetTemperature };
  const view = render(<PrinterCard printer={shown} actions={actions} />);
  return { onSetTemperature, view, actions };
}

const panel = (name: string) => screen.queryByRole("dialog", { name });
const tile = (name: RegExp) => screen.getByRole("button", { name });
/** Opens the fold under the graph, where Set temperature is. */
const fold = (shown: ReturnType<typeof within>) => shown.getByText("Details and Set temperature");

async function openBambuChamber(access: Pick<Printer, "bambu_controls" | "developer_mode">) {
  const user = userEvent.setup();
  const api = fakeApi({
    "GET /api/printers/1/history": { body: history() },
    "POST /api/printers/1/controls": { status: 204 },
  });
  const bambu = h2c({
    model: x1cModel,
    chamber_temp: 41,
    settable: ["chamber"],
    details: { ...noDetails, air_duct: { mode: 0, modes: [0, 1] } },
    ...access,
  });
  const actions = {
    onSetTemperature: (heater: string, target: number) => setTemperature(bambu, heater, target),
    onSetAirDuct: (mode: number) => setAirDuct(bambu, mode),
  };
  render(<Temperatures printer={bambu} actions={actions} />);
  await user.click(tile(/^Chamber/));
  return { user, api, shown: within(screen.getByRole("dialog", { name: "Chamber" })) };
}

describe("a temperature tile's panel", () => {
  test("shows the reading, the target, and the nozzle's details, with the toolhead in use marked Active", async () => {
    const user = userEvent.setup();
    card(h2c());
    await user.click(tile(/^Left/));
    expect(tile(/^Left/).getAttribute("aria-expanded")).toBe("true");
    const shown = within(panel("Left nozzle") as HTMLElement);
    expect(shown.getByText("Active")).toBeTruthy();
    expect(shown.getByText("At target")).toBeTruthy();
    expect(shown.getByText("0.4 mm")).toBeTruthy();
    expect(shown.getByText("Hardened steel")).toBeTruthy();
    expect(shown.getByText("High flow")).toBeTruthy();
  });

  test("Set temperature opens straight under its fold at the target now, Off, and sends a chosen preset", async () => {
    const user = userEvent.setup();
    const { onSetTemperature } = card(h2c());
    await user.click(tile(/^Right/));
    const shown = within(panel("Right nozzle") as HTMLElement);
    expect(shown.queryByText("Active")).toBeNull();
    expect(shown.getByText("Off", { selector: "small" })).toBeTruthy();
    expect(shown.getByText("ABS · Black")).toBeTruthy();
    expect(shown.getByText("Bambu ABS · slot 1")).toBeTruthy();
    await user.click(fold(shown));
    expect(shown.queryByRole("button", { name: "Set temperature" })).toBeNull();
    expect(shown.getByRole("form", { name: "Set temperature" })).toBeTruthy();
    expect((shown.getByLabelText("Temperature in degrees") as HTMLInputElement).value).toBe("0");
    expect(shown.getByRole("button", { name: "Off" }).getAttribute("aria-pressed")).toBe("true");
    expect(shown.getByRole("button", { name: "ABS · 255°" }).getAttribute("aria-pressed")).toBe("false");
    expect(shown.queryByRole("button", { name: /^ABS 2/ })).toBeNull();
    expect(shown.getByText("Up to 300 °C for this nozzle.")).toBeTruthy();
    await user.click(shown.getByRole("button", { name: "ABS · 255°" }));
    await user.click(shown.getByRole("button", { name: "Raise by 5°" }));
    expect(shown.getByText("Custom")).toBeTruthy();
    await user.click(shown.getByRole("button", { name: "Heat to 260°" }));
    expect(onSetTemperature.mock.calls).toEqual([["Right", 260]]);
    expect(panel("Right nozzle")).toBeNull();
    expect(document.activeElement).toBe(tile(/^Right/));
  });

  test("a refusal stays and says why; Cancel folds it and puts the value back, and Escape closes without sending", async () => {
    const user = userEvent.setup();
    const { onSetTemperature } = card(h2c(), { ok: false, notice: "Too hot for this nozzle." });
    await user.click(tile(/^Right/));
    const shown = within(panel("Right nozzle") as HTMLElement);
    await user.click(fold(shown));
    const field = shown.getByLabelText("Temperature in degrees");
    await user.clear(field);
    await user.type(field, "999");
    await user.click(shown.getByRole("button", { name: "Heat to 999°" }));
    expect((await shown.findByRole("alert")).textContent).toBe("Too hot for this nozzle.");
    await user.click(shown.getByRole("button", { name: "Cancel" }));
    expect((fold(shown).closest("details") as HTMLDetailsElement).open).toBe(false);
    await user.click(fold(shown));
    expect((shown.getByLabelText("Temperature in degrees") as HTMLInputElement).value).toBe("0");
    expect(shown.queryByRole("alert")).toBeNull();
    await user.keyboard("{Escape}");
    expect(panel("Right nozzle")).toBeNull();
    expect(onSetTemperature).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(tile(/^Right/));
  });
});

describe("a temperature tile's panel, setting", () => {
  test("the bed starts at its target and offers fixed presets when no filament range is known", async () => {
    const user = userEvent.setup();
    card(h2c({ slots: [] }));
    await user.click(tile(/^Bed/));
    const shown = within(panel("Bed") as HTMLElement);
    await user.click(fold(shown));
    const chips = ["Off", "PLA 55°", "PETG 75°", "ABS 90°"].map((name) => shown.getByRole("button", { name }));
    expect(nth(chips, 0).getAttribute("aria-pressed")).toBe("true");
    expect(shown.getByText("Up to 120 °C for the bed.")).toBeTruthy();
  });

  test("offers no change until one is made, and nothing between off and the room's temperature", async () => {
    const user = userEvent.setup();
    const { onSetTemperature } = card(h2c({ slots: [] }));
    await user.click(tile(/^Bed/));
    const shown = within(panel("Bed") as HTMLElement);
    await user.click(fold(shown));
    const field = shown.getByLabelText("Temperature in degrees") as HTMLInputElement;
    const action = () => shown.queryByRole("button", { name: /^(Heat|Cool|Turn)/ });
    expect(field.value).toBe("0");
    expect(action()).toBeNull();
    expect(shown.getByRole("button", { name: "Cancel" })).toBeTruthy();

    await user.click(shown.getByRole("button", { name: "Raise by 5°" }));
    expect(field.value).toBe("25");
    expect(action()?.textContent).toBe("Heat to 25°");
    await user.click(shown.getByRole("button", { name: "Lower by 5°" }));
    expect(field.value).toBe("0");
    expect(action()).toBeNull();

    await user.clear(field);
    await user.type(field, "5");
    expect(shown.getByText(/^Nothing between Off and 25°/)).toBeTruthy();
    expect(action()).toBeNull();
    await user.click(shown.getByRole("button", { name: "PLA 55°" }));
    expect(shown.queryByText(/^Nothing between Off/)).toBeNull();
    await user.click(shown.getByRole("button", { name: "Heat to 55°" }));
    expect(onSetTemperature.mock.calls).toEqual([["bed", 55]]);
  });

  test("while printing, Set temperature says temperatures wait for idle", async () => {
    const user = userEvent.setup();
    card(h2c({ job_state: "printing" }));
    await user.click(tile(/^Right/));
    const shown = within(panel("Right nozzle") as HTMLElement);
    await user.click(fold(shown));
    expect(shown.getByText(notices.idleOnly)).toBeTruthy();
    expect(shown.queryByRole("form", { name: "Set temperature" })).toBeNull();
  });

  test("a heater Prism3D cannot set shows its reading and details only", async () => {
    const user = userEvent.setup();
    card(h2c({ settable: [], chamber_temp: 41 }));
    await user.click(tile(/^Left/));
    const left = within(panel("Left nozzle") as HTMLElement);
    expect(left.getByText("Details")).toBeTruthy();
    expect(left.queryByRole("form", { name: "Set temperature" })).toBeNull();
    await user.click(tile(/^Chamber/));
    const chamber = within(panel("Chamber") as HTMLElement);
    expect(chamber.getByText("No target set")).toBeTruthy();
    expect(chamber.queryByText("Heater")).toBeNull();
  });
});

describe("the Bambu chamber panel", () => {
  test("a reported Off mode keeps chamber details read-only even if setters are supplied", async () => {
    const { user, api, shown } = await openBambuChamber({ bambu_controls: "manual", developer_mode: "off" });
    expect(shown.getByText("41°")).toBeTruthy();
    expect(shown.getByText("Built in")).toBeTruthy();
    expect(shown.getByText("Monitoring only")).toBeTruthy();
    expect(shown.queryByText("Details and Set temperature")?.textContent).toBeUndefined();
    await user.click(shown.getByText("Details"));
    const duct = shown.getByRole<HTMLButtonElement>("button", { name: "Air duct: Exhaust" });
    expect(duct.disabled).toBe(true);
    await user.click(duct);
    expect(api.sent("POST", "/api/printers/1/controls")).toEqual([]);
  });

  test.each([
    { bambu_controls: "manual", developer_mode: "unverified" },
    { bambu_controls: "verified", developer_mode: "on" },
  ] as const)("a $bambu_controls connection offers explicit chamber changes", async (access) => {
    const { user, api, shown } = await openBambuChamber(access);
    await user.click(fold(shown));
    await user.click(shown.getByRole("button", { name: "Air duct: Exhaust" }));
    await user.click(shown.getByRole("button", { name: "45°" }));
    await user.click(shown.getByRole("button", { name: "Heat to 45°" }));
    expect(screen.queryByRole("dialog", { name: "Chamber" })).toBeNull();
    expect(api.sent("POST", "/api/printers/1/controls").map(({ body }) => body)).toEqual([
      { control: "set_air_duct", mode: 1, automatic: false },
      { control: "set_temperature", heater: "chamber", target: 45, automatic: false },
    ]);
  });

  test("a monitoring card without an editor keeps chamber readings and shows a disabled air duct", async () => {
    const user = userEvent.setup();
    const api = fakeApi({ "GET /api/printers/1/history": { body: history() } });
    render(
      <PrinterCard
        printer={printer({
          model: x1cModel,
          developer_mode: "off",
          chamber_temp: 41,
          details: { ...noDetails, air_duct: { mode: 0, modes: [0, 1] } },
        })}
      />,
    );
    expect(screen.getByText("Developer Mode is off")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^Monitoring only/ })).toBeNull();
    await user.click(tile(/^Chamber/));
    const shown = within(screen.getByRole("dialog", { name: "Chamber" }));
    expect(shown.getByText("41°")).toBeTruthy();
    expect(shown.getByText(/Readings keep updating/)).toBeTruthy();
    expect(shown.queryByRole("button", { name: "Open Edit printer" })).toBeNull();
    await user.click(shown.getByText("Details"));
    const duct = shown.getByRole<HTMLButtonElement>("button", { name: "Air duct: Exhaust" });
    expect(duct.disabled).toBe(true);
    expect(duct.getAttribute("title")).toBeNull();
    await user.click(duct);
    expect(shown.queryByRole("alert")).toBeNull();
    expect(api.sent("POST", "/api/printers/1/controls")).toEqual([]);
  });
});

describe("a temperature tile's panel, dismissal and updates", () => {
  test("one is open at a time; its own tile, the close button, or pressing elsewhere closes it", async () => {
    const user = userEvent.setup();
    card(h2c());
    await user.click(tile(/^Left/));
    await user.click(tile(/^Right/));
    expect(panel("Left nozzle")).toBeNull();
    expect(panel("Right nozzle")).toBeTruthy();
    await user.click(tile(/^Right/));
    expect(panel("Right nozzle")).toBeNull();
    await user.click(tile(/^Bed/));
    await user.click(within(panel("Bed") as HTMLElement).getByRole("button", { name: "Close" }));
    expect(panel("Bed")).toBeNull();
    expect(document.activeElement).toBe(tile(/^Bed/));
    await user.click(tile(/^Bed/));
    await user.click(screen.getByRole("heading", { name: "h2c" }));
    expect(panel("Bed")).toBeNull();
  });

  test("follows the live reading, and a late answer cannot close a panel opened since", async () => {
    const user = userEvent.setup();
    let answer: (outcome: Outcome) => void = () => {};
    const late = () => new Promise<Outcome>((resolve) => (answer = resolve));
    const { view, actions } = card(h2c(), late);
    await user.click(tile(/^Right/));
    const shown = within(panel("Right nozzle") as HTMLElement);
    await user.click(fold(shown));
    await user.click(shown.getByRole("button", { name: "ABS · 255°" }));
    await user.click(screen.getByRole("button", { name: "Heat to 255°" }));
    await user.click(tile(/^Left/));
    await user.click(tile(/^Right/));
    await act(async () => answer({ ok: true }));
    expect(panel("Right nozzle")).toBeTruthy();
    const warmer = h2c();
    warmer.toolheads = [nth(warmer.toolheads, 0), { ...nth(warmer.toolheads, 1), temperature: 120 }];
    view.rerender(<PrinterCard printer={warmer} actions={actions} />);
    expect(within(panel("Right nozzle") as HTMLElement).getByText("120°")).toBeTruthy();
    expect(within(panel("Right nozzle") as HTMLElement).getByText("Cooling")).toBeTruthy();
  });
});
