import { afterEach, describe, expect, jest, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
import { printer } from "../../__tests__/fixtures";
import { PrinterCard } from "../printer-card";

const nozzle = (temperature: number) =>
  printer({ toolheads: [{ label: "T1", temperature, target: 220, active: true }], settable: ["T1"] });

/** The nozzle tile's line under its reading, by the text it should show. */
function caption(text: string) {
  return within(screen.getByRole("button", { name: /220°/ })).getByText(text);
}

afterEach(() => {
  jest.useRealTimers();
});

/** Heater set, then at target (Figma, Event workflows). */
describe("a heater reaching its target", () => {
  test("shows the target with a heat dot while heating, then at it with a tick for a minute", () => {
    jest.useFakeTimers();
    const { rerender } = render(<PrinterCard printer={nozzle(180)} />);
    expect(caption("→ 220°").className).toBe("heat");

    rerender(<PrinterCard printer={nozzle(219.5)} />);
    expect(caption("at 220° ✓").className).toBe("reached");

    act(() => jest.advanceTimersByTime(59_000));
    rerender(<PrinterCard printer={nozzle(220)} />);
    expect(caption("at 220° ✓")).toBeTruthy();

    act(() => jest.advanceTimersByTime(1_000));
    expect(caption("at 220°").className).toBe("");
  });

  test("a heater already at its target when the card opens gets no tick", () => {
    render(<PrinterCard printer={nozzle(220)} />);
    expect(caption("at 220°")).toBeTruthy();
  });

  test("a heater that drifts off its target and back gets the tick again", () => {
    const { rerender } = render(<PrinterCard printer={nozzle(220)} />);
    rerender(<PrinterCard printer={nozzle(200)} />);
    expect(caption("→ 220°")).toBeTruthy();
    rerender(<PrinterCard printer={nozzle(220)} />);
    expect(caption("at 220° ✓")).toBeTruthy();
  });
});
