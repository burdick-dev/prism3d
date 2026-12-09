import { describe, expect, jest, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { printer } from "../../__tests__/fixtures";
import { type NozzleInfo, noDetails } from "../../data/details";
import { PrinterCard } from "../printer-card";

const plain: NozzleInfo = {
  diameter: 0.4,
  material: null,
  flow: null,
  wear: null,
  max_temp: null,
  serial: null,
  filament: null,
  filament_id: null,
  filament_color: null,
};
const left: NozzleInfo = { ...plain, material: "Tungsten carbide", flow: "Standard", wear: 0 };
const right: NozzleInfo = {
  ...plain,
  material: "Hardened steel",
  flow: "Standard",
  wear: 128,
  max_temp: 350,
  serial: "20D06A611028206",
  filament: "Generic PETG",
  filament_color: "#D9D9D6",
};

function h2c() {
  render(
    <PrinterCard
      printer={printer({
        name: "h2c",
        toolheads: [
          { label: "Left", temperature: 23, target: null, active: false, nozzle: left },
          { label: "Right", temperature: 28, target: null, active: true, nozzle: right },
        ],
        details: {
          ...noDetails,
          nozzles: [
            {
              label: "1",
              diameter: 0.4,
              color: "#1F4FBF",
              active: false,
              status: "docked",
              info: { ...plain, flow: "High flow" },
            },
            { label: "2", diameter: 0.4, color: null, active: true, status: "in_use", info: right },
          ],
        },
      })}
    />,
  );
}

const tile = (name: RegExp) => screen.getByRole("button", { name });
const details = (name: string) => screen.queryByRole("region", { name });

describe("a nozzle's details in the rack", () => {
  test("open from a nozzle in the rack, with its status", async () => {
    const user = userEvent.setup();
    h2c();
    await user.hover(tile(/^1/));
    const shown = within(details("Nozzle Toolhead 1") as HTMLElement);
    expect(shown.getByText("Docked")).toBeTruthy();
    expect(shown.getByText("High flow")).toBeTruthy();
    expect(shown.queryByText("Serial")).toBeNull();
    expect(shown.queryByText("Filament")).toBeNull();
  });

  test("show a long serial whole in its tooltip, and say the filament's colour to screen readers", async () => {
    const user = userEvent.setup();
    h2c();
    await user.hover(tile(/^2/));
    const shown = within(details("Nozzle Toolhead 2") as HTMLElement);
    expect(shown.getByText("In use")).toBeTruthy();
    expect(shown.getByText("128%")).toBeTruthy();
    expect(shown.getByText("Generic PETG")).toBeTruthy();
    expect(shown.getByText("20D06A611028206").getAttribute("title")).toBe("20D06A611028206");
    expect(shown.getByText(", colour #D9D9D6")).toBeTruthy();
  });

  test("a temperature tile opens its panel instead, not hover details", async () => {
    const user = userEvent.setup();
    h2c();
    await user.hover(tile(/^Right/));
    expect(details("Nozzle Right")).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("a nozzle's details in the rack, more", () => {
  test("Escape leaves focus where it was when the details were opened by the pointer", async () => {
    const user = userEvent.setup();
    render(<button type="button">Elsewhere</button>);
    h2c();
    const elsewhere = screen.getByRole("button", { name: "Elsewhere" });
    elsewhere.focus();
    await user.hover(tile(/^1/));
    await user.keyboard("{Escape}");
    expect(details("Nozzle Toolhead 1")).toBeNull();
    expect(document.activeElement).toBe(elsewhere);
  });

  test("focus arriving inside during the close delay keeps them open", async () => {
    jest.useFakeTimers();
    try {
      const user = userEvent.setup({ advanceTimers: jest.advanceTimersByTime });
      h2c();
      await user.hover(tile(/^1/));
      await user.unhover(tile(/^1/));
      act(() => tile(/^1/).focus());
      act(() => jest.advanceTimersByTime(300));
      expect(details("Nozzle Toolhead 1")).toBeTruthy();
    } finally {
      jest.useRealTimers();
    }
  });

  test("a close timer that fires after Escape does not stop a later leave from closing them", async () => {
    jest.useFakeTimers();
    try {
      const user = userEvent.setup({ advanceTimers: jest.advanceTimersByTime });
      h2c();
      await user.hover(tile(/^1/));
      await user.keyboard("{Escape}");
      await user.unhover(tile(/^1/));
      act(() => jest.advanceTimersByTime(300));
      act(() => tile(/^1/).focus());
      expect(details("Nozzle Toolhead 1")).toBeTruthy();
      await user.hover(screen.getByRole("heading", { name: "h2c" }));
      act(() => jest.advanceTimersByTime(300));
      expect(details("Nozzle Toolhead 1")).toBeNull();
    } finally {
      jest.useRealTimers();
    }
  });
});
