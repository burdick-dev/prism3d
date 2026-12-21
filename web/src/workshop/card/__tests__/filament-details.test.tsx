import { describe, expect, jest, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { printer, x1cModel } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import type { Slot } from "../../data/printers";
import { PrinterCard } from "../printer-card";

const cobalt: Slot = {
  index: 1,
  loaded: true,
  material: "PLA",
  color: "#0056B8",
  unit: 0,
  remaining: 94,
  filament: {
    name: "PLA Basic",
    color_name: "Cobalt Blue",
    id: "GFA00",
    nozzle_min: 190,
    nozzle_max: 230,
    k: 0.02,
    brand: "Bambu Lab",
    cataloged: true,
  },
};

function card(slots: Slot[]) {
  render(
    <PrinterCard
      printer={printer({
        model: x1cModel,
        slots,
        details: { ...noDetails, units: [{ name: "AMS 1", humidity: null, temperature: null }] },
      })}
    />,
  );
}

const details = () => screen.queryByRole("region", { name: "Filament in Slot 1 · AMS 1" });

describe("a slot's filament details", () => {
  test("open on hover with the color, brand, what is known, and where it came from", async () => {
    jest.useFakeTimers();
    try {
      const user = userEvent.setup({ advanceTimers: jest.advanceTimersByTime });
      card([cobalt]);
      expect(details()).toBeNull();
      await user.hover(screen.getByRole("button", { name: /PLA/ }));
      const shown = within(details() as HTMLElement);
      expect(shown.getByRole("heading", { name: "Cobalt Blue" })).toBeTruthy();
      expect(shown.getByText("Bambu Lab")).toBeTruthy();
      expect(shown.getByText("190–230°")).toBeTruthy();
      expect(shown.getByText("0.020")).toBeTruthy();
      expect(shown.getByRole("link", { name: "Open Filament Database" }).getAttribute("href")).toBe(
        "https://openfilamentdatabase.org",
      );
      await user.unhover(screen.getByRole("button", { name: /PLA/ }));
      act(() => jest.advanceTimersByTime(100));
      expect(details()).toBeTruthy();
      act(() => jest.advanceTimersByTime(100));
      expect(details()).toBeNull();
    } finally {
      jest.useRealTimers();
    }
  });

  test("open from the keyboard, and close on Escape with focus back on the slot", async () => {
    const user = userEvent.setup();
    card([cobalt]);
    await user.tab();
    const slot = screen.getByRole("button", { name: /PLA/ });
    expect(slot.getAttribute("aria-expanded")).toBe("true");
    expect(details()).toBeTruthy();
    await user.keyboard("{Escape}");
    expect(details()).toBeNull();
    expect(document.activeElement).toBe(slot);
    expect(slot.getAttribute("aria-expanded")).toBe("false");
  });

  test("close on Escape when they were opened by hovering, and from the link inside them", async () => {
    const user = userEvent.setup();
    card([cobalt]);
    const slot = screen.getByRole("button", { name: /PLA/ });
    await user.hover(slot);
    await user.keyboard("{Escape}");
    expect(details()).toBeNull();
    expect(slot.getAttribute("aria-expanded")).toBe("false");
    await user.click(slot);
    await user.tab();
    expect(document.activeElement?.textContent).toBe("Open Filament Database");
    await user.keyboard("{Escape}");
    expect(details()).toBeNull();
    expect(document.activeElement).toBe(slot);
  });

  test("tell a screen reader what opened", async () => {
    const user = userEvent.setup();
    card([cobalt]);
    await user.hover(screen.getByRole("button", { name: /PLA/ }));
    expect(screen.getByText("Cobalt Blue, PLA Basic, Bambu Lab, 94% left").getAttribute("aria-live")).toBe("polite");
  });

  test("leave out the source when the catalog did not describe the filament", async () => {
    const user = userEvent.setup();
    card([{ ...cobalt, filament: { ...(cobalt.filament as NonNullable<Slot["filament"]>), cataloged: false } }]);
    await user.click(screen.getByRole("button", { name: /PLA/ }));
    expect(within(details() as HTMLElement).queryByRole("link", { name: "Open Filament Database" })).toBeNull();
  });

  test("an empty slot has nothing to open", () => {
    card([{ index: 1, loaded: false, material: null, color: null, unit: 0 }]);
    expect(screen.queryByRole("button", { name: /Empty/ })).toBeNull();
    expect(screen.getByText("Empty")).toBeTruthy();
  });
});

describe("a slot's filament details and the pointer", () => {
  test("close a moment after the pointer moves onto the rest of the card", async () => {
    jest.useFakeTimers();
    try {
      const user = userEvent.setup({ advanceTimers: jest.advanceTimersByTime });
      card([cobalt]);
      await user.hover(screen.getByRole("button", { name: /PLA/ }));
      await user.hover(screen.getByRole("heading", { name: "U1" }));
      expect(details()).toBeTruthy();
      act(() => jest.advanceTimersByTime(200));
      expect(details()).toBeNull();
    } finally {
      jest.useRealTimers();
    }
  });

  test("stay open while the pointer crosses from the slot onto them", async () => {
    jest.useFakeTimers();
    try {
      const user = userEvent.setup({ advanceTimers: jest.advanceTimersByTime });
      card([cobalt]);
      await user.hover(screen.getByRole("button", { name: /PLA/ }));
      const popover = (details() as HTMLElement).parentElement as HTMLElement;
      await user.hover(popover);
      await user.hover(within(details() as HTMLElement).getByRole("link", { name: "Open Filament Database" }));
      act(() => jest.advanceTimersByTime(1000));
      expect(details()).toBeTruthy();
    } finally {
      jest.useRealTimers();
    }
  });
});
