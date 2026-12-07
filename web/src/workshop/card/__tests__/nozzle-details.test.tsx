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
            { label: "2", diameter: 0.4, color: null, active: true, status: "in_use", info: plain },
          ],
        },
      })}
    />,
  );
}

const tile = (name: RegExp) => screen.getByRole("button", { name });
const details = (name: string) => screen.queryByRole("region", { name });

describe("a nozzle's details", () => {
  test("open from a toolhead's temperature tile and show that nozzle alone", async () => {
    const user = userEvent.setup();
    h2c();
    await user.hover(tile(/^Right/));
    const shown = within(details("Nozzle Right") as HTMLElement);
    expect(shown.getByRole("heading", { name: "Right" })).toBeTruthy();
    expect(shown.getByText("In use")).toBeTruthy();
    expect(shown.getByText("128%")).toBeTruthy();
    expect(shown.getByText("Generic PETG")).toBeTruthy();
    expect(details("Nozzle Left")).toBeNull();
  });

  test("mark the other toolhead Idle and leave out what it does not report", async () => {
    const user = userEvent.setup();
    h2c();
    await user.hover(tile(/^Left/));
    const shown = within(details("Nozzle Left") as HTMLElement);
    expect(shown.getByText("Idle")).toBeTruthy();
    expect(shown.getByText("Tungsten carbide")).toBeTruthy();
    expect(shown.queryByText("Serial")).toBeNull();
    expect(shown.queryByText("Filament")).toBeNull();
  });

  test("open from a nozzle in the rack, with its status", async () => {
    const user = userEvent.setup();
    h2c();
    await user.hover(tile(/^1/));
    const shown = within(details("Nozzle Toolhead 1") as HTMLElement);
    expect(shown.getByText("Docked")).toBeTruthy();
    expect(shown.getByText("High flow")).toBeTruthy();
  });

  test("a printer's only nozzle shows its details without a status", async () => {
    const user = userEvent.setup();
    render(
      <PrinterCard
        printer={printer({ toolheads: [{ label: "T1", temperature: 220, target: 220, active: false, nozzle: plain }] })}
      />,
    );
    await user.hover(tile(/^Nozzle/));
    const shown = within(details("Nozzle") as HTMLElement);
    expect(shown.getByText("0.4 mm")).toBeTruthy();
    expect(shown.queryByText(/In use|Idle/)).toBeNull();
  });

  test("a nozzle the printer lists with nothing to show opens nothing", () => {
    const empty = { ...plain, diameter: null };
    render(
      <PrinterCard
        printer={printer({ toolheads: [{ label: "T1", temperature: 220, target: 220, active: false, nozzle: empty }] })}
      />,
    );
    expect(screen.queryByRole("button", { name: /^Nozzle/ })).toBeNull();
  });

  test("move sideways to stay inside a narrow window", async () => {
    const measure = HTMLElement.prototype.getBoundingClientRect;
    HTMLElement.prototype.getBoundingClientRect = function () {
      return this.classList.contains("hover-popover")
        ? ({ left: -26, right: 246, top: 0, bottom: 200, width: 272, height: 200 } as DOMRect)
        : measure.call(this);
    };
    try {
      const user = userEvent.setup();
      h2c();
      await user.hover(tile(/^Left/));
      const popover = (details("Nozzle Left") as HTMLElement).parentElement as HTMLElement;
      expect(popover.style.getPropertyValue("--shift")).toBe("34px");
    } finally {
      HTMLElement.prototype.getBoundingClientRect = measure;
    }
  });

  test("show a loaded filament's colour and id when the printer gives no name", async () => {
    const user = userEvent.setup();
    const colourOnly = { ...plain, diameter: null, filament_color: "#1F4FBF" };
    const idOnly = { ...plain, diameter: null, filament_id: "GFX01", filament_color: "#D9D9D6" };
    render(
      <PrinterCard
        printer={printer({
          toolheads: [
            { label: "T1", temperature: 22, target: 0, active: false, nozzle: colourOnly },
            { label: "T2", temperature: 22, target: 0, active: true, nozzle: idOnly },
          ],
        })}
      />,
    );
    await user.hover(tile(/^T1/));
    expect(within(details("Nozzle T1") as HTMLElement).getByText("#1F4FBF")).toBeTruthy();
    await user.hover(tile(/^T2/));
    expect(within(details("Nozzle T2") as HTMLElement).getByText("GFX01")).toBeTruthy();
  });

  test("a heater the printer does not describe opens nothing", () => {
    render(
      <PrinterCard printer={printer({ toolheads: [{ label: "T1", temperature: 220, target: 220, active: false }] })} />,
    );
    expect(screen.queryByRole("button", { name: /^Nozzle/ })).toBeNull();
    expect(screen.getByText("Nozzle")).toBeTruthy();
  });
});

describe("a nozzle's details, more", () => {
  test("open below the tile when there is no room above", async () => {
    const measure = HTMLElement.prototype.getBoundingClientRect;
    HTMLElement.prototype.getBoundingClientRect = function () {
      return this.classList.contains("hover-popover")
        ? ({ left: 20, right: 292, top: -120, bottom: 100, width: 272, height: 220 } as DOMRect)
        : measure.call(this);
    };
    try {
      const user = userEvent.setup();
      h2c();
      await user.hover(tile(/^Right/));
      const popover = (details("Nozzle Right") as HTMLElement).parentElement as HTMLElement;
      expect(popover.classList.contains("below")).toBe(true);
    } finally {
      HTMLElement.prototype.getBoundingClientRect = measure;
    }
  });

  test("show a long serial whole in its tooltip, and say the filament's colour to screen readers", async () => {
    const user = userEvent.setup();
    h2c();
    await user.hover(tile(/^Right/));
    const shown = within(details("Nozzle Right") as HTMLElement);
    expect(shown.getByText("20D06A611028206").getAttribute("title")).toBe("20D06A611028206");
    expect(shown.getByText(", colour #D9D9D6")).toBeTruthy();
  });

  test("give no status when the printer does not say which toolhead is active", async () => {
    const user = userEvent.setup();
    render(
      <PrinterCard
        printer={printer({
          toolheads: [
            { label: "Left", temperature: 23, target: null, active: false, nozzle: left },
            { label: "Right", temperature: 28, target: null, active: false, nozzle: right },
          ],
        })}
      />,
    );
    await user.hover(tile(/^Left/));
    expect(within(details("Nozzle Left") as HTMLElement).queryByText(/Idle|In use/)).toBeNull();
  });

  test("Escape leaves focus where it was when the details were opened by the pointer", async () => {
    const user = userEvent.setup();
    render(
      <>
        <button type="button">Elsewhere</button>
        <PrinterCard
          printer={printer({ toolheads: [{ label: "T1", temperature: 22, target: 0, active: false, nozzle: right }] })}
        />
      </>,
    );
    const elsewhere = screen.getByRole("button", { name: "Elsewhere" });
    elsewhere.focus();
    await user.hover(tile(/^Nozzle/));
    await user.keyboard("{Escape}");
    expect(details("Nozzle")).toBeNull();
    expect(document.activeElement).toBe(elsewhere);
  });

  test("focus arriving inside during the close delay keeps them open", async () => {
    jest.useFakeTimers();
    try {
      const user = userEvent.setup({ advanceTimers: jest.advanceTimersByTime });
      h2c();
      await user.hover(tile(/^Right/));
      await user.unhover(tile(/^Right/));
      act(() => tile(/^Right/).focus());
      act(() => jest.advanceTimersByTime(300));
      expect(details("Nozzle Right")).toBeTruthy();
    } finally {
      jest.useRealTimers();
    }
  });

  test("a close timer that fires after Escape does not stop a later leave from closing them", async () => {
    jest.useFakeTimers();
    try {
      const user = userEvent.setup({ advanceTimers: jest.advanceTimersByTime });
      h2c();
      await user.hover(tile(/^Right/));
      await user.keyboard("{Escape}");
      await user.unhover(tile(/^Right/));
      act(() => jest.advanceTimersByTime(300));
      act(() => tile(/^Right/).focus());
      expect(details("Nozzle Right")).toBeTruthy();
      await user.hover(screen.getByRole("heading", { name: "h2c" }));
      act(() => jest.advanceTimersByTime(300));
      expect(details("Nozzle Right")).toBeNull();
    } finally {
      jest.useRealTimers();
    }
  });
});
