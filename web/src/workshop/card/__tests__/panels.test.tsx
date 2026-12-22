import { describe, expect, mock, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import { history, printer } from "../../__tests__/fixtures";
import { type NozzleInfo, noDetails } from "../../data/details";
import type { Printer } from "../../data/printers";
import { PrinterCard } from "../printer-card";

const nozzle: NozzleInfo = {
  diameter: 0.4,
  material: "Hardened steel",
  flow: null,
  wear: null,
  max_temp: null,
  serial: null,
  filament: null,
  filament_id: "GFA00",
  filament_color: null,
};

/** A one-nozzle printer whose nozzle is fed from AMS 1, with a part fan a person sets. */
function single(overrides: Partial<Printer> = {}) {
  return printer({
    name: "a1",
    job_state: "standby",
    toolheads: [{ label: "T1", temperature: 30, target: 210, active: true, nozzle }],
    slots: [
      {
        index: 2,
        unit: 0,
        loaded: true,
        material: "PLA",
        color: "#00AE42",
        filament: {
          name: "PLA Basic",
          color_name: "Bambu Green",
          id: "GFA00",
          nozzle_min: null,
          nozzle_max: null,
          k: null,
        },
      },
    ],
    settable: ["T1", "bed"],
    details: {
      ...noDetails,
      fans: [{ label: "Part", percent: 0, id: "fan" }],
      units: [{ name: "AMS 1", humidity: null, temperature: null }],
    },
    ...overrides,
  });
}

function card(shown: Printer) {
  fakeApi({ "GET /api/printers/1/history": { body: history() } });
  const answer = mock(async () => ({ ok: true }) as const);
  const actions = {
    busy: false,
    onEdit() {},
    onRemove() {},
    onControl() {},
    onStop() {},
    onSetTemperature: answer,
    onSetFan: answer,
  };
  const view = render(<PrinterCard printer={shown} actions={actions} />);
  return { view, actions };
}

const panel = (name: string) => screen.queryByRole("dialog", { name });

describe("panels", () => {
  test("a printer's only nozzle shows the slot feeding it, found by its toolhead", async () => {
    const user = userEvent.setup();
    card(single());
    await user.click(screen.getByRole("button", { name: /^Nozzle/ }));
    const shown = within(panel("Nozzle") as HTMLElement);
    expect(shown.getByText("PLA · Bambu Green")).toBeTruthy();
    expect(shown.getByText("PLA Basic · AMS 1 · slot 2")).toBeTruthy();
  });

  test("Set temperature opens at the target the printer reports each time its fold opens, dropping what was typed", async () => {
    const user = userEvent.setup();
    const { view, actions } = card(single({ slots: [] }));
    await user.click(screen.getByRole("button", { name: /^Nozzle/ }));
    const warmer = single({ slots: [] });
    warmer.toolheads = [{ ...nth(warmer.toolheads, 0), target: 230 }];
    view.rerender(<PrinterCard printer={warmer} actions={actions} />);
    const shown = within(panel("Nozzle") as HTMLElement);
    const fold = shown.getByText("Details and Set temperature");
    await user.click(fold);
    const field = () => (shown.getByLabelText("Temperature in degrees") as HTMLInputElement).value;
    expect(field()).toBe("230");
    await user.clear(shown.getByLabelText("Temperature in degrees"));
    await user.type(shown.getByLabelText("Temperature in degrees"), "260");
    expect(field()).toBe("260");
    await user.click(fold);
    const off = single({ slots: [] });
    off.toolheads = [{ ...nth(off.toolheads, 0), target: 0 }];
    view.rerender(<PrinterCard printer={off} actions={actions} />);
    await user.click(fold);
    expect(field()).toBe("0");
  });

  test("opening a fan's panel from the keyboard closes a temperature panel that is open", async () => {
    const user = userEvent.setup();
    card(single());
    await user.click(screen.getByRole("button", { name: /^Nozzle/ }));
    expect(panel("Nozzle")).toBeTruthy();
    screen.getByRole("button", { name: /^Part/ }).focus();
    await user.keyboard("{Enter}");
    expect(panel("Part fan")).toBeTruthy();
    expect(panel("Nozzle")).toBeNull();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
