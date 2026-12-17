import { describe, expect, jest, test } from "bun:test";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { printer } from "../../__tests__/fixtures";
import type { Slot } from "../../data/printers";
import { PrinterCard } from "../printer-card";

/** What a Prusa printer reports: one external holder, empty because it cannot say. */
const prusa: Slot = {
  index: 1,
  loaded: false,
  material: null,
  color: null,
  external: true,
  unreported: true,
  holder: "external",
};
const place = { code: "place-p", name: "Core One External", position: null };

describe("a printer that cannot say whether its external holder has filament", () => {
  test("shows it empty until a spool is assigned", async () => {
    fakeApi({ "GET /api/filament/printer-slot": { body: { spool: null, placed: null, color: null, place } } });
    render(<PrinterCard printer={printer({ slots: [prusa] })} />);
    expect(await screen.findByRole("button", { name: /Empty/ })).toBeTruthy();
    expect(screen.queryByText("PLA")).toBeNull();
  });

  test("shows the spool put in its place, as loaded", async () => {
    const placed = {
      code: "YEL01",
      color_name: "Yellow",
      material: "PLA",
      hex: "#F5F020",
      remaining_weight_grams: 800,
    };
    fakeApi({ "GET /api/filament/printer-slot": { body: { spool: null, placed, color: null, place } } });
    render(<PrinterCard printer={printer({ slots: [prusa] })} />);
    expect(await screen.findByRole("button", { name: /PLA/ })).toBeTruthy();
  });

  test("goes back to a plain empty holder when the filament service no longer has a place for it", async () => {
    const api = fakeApi({
      "GET /api/filament/printer-slot": { body: { spool: null, placed: null, color: null, place } },
    });
    jest.useFakeTimers();
    try {
      render(<PrinterCard printer={printer({ slots: [prusa] })} />);
      expect(await screen.findByRole("button", { name: /Empty/ })).toBeTruthy();
      api.route("GET /api/filament/printer-slot", {
        body: { spool: null, placed: null, color: null, place: null },
      });
      await act(async () => {
        jest.advanceTimersByTime(31_000);
      });
      await waitFor(() => expect(screen.queryByRole("button", { name: /Empty/ })).toBeNull());
      expect(screen.getByText("Empty").closest("p")?.className).toBe("slot empty-slot");
    } finally {
      jest.useRealTimers();
    }
  });

  test("says nothing of a spool it could not look for, and tries again when asked", async () => {
    const user = userEvent.setup();
    const placed = {
      code: "YEL01",
      color_name: "Yellow",
      material: "PLA",
      hex: "#F5F020",
      remaining_weight_grams: 800,
    };
    let calls = 0;
    fakeApi({
      "GET /api/filament/printer-slot": () =>
        ++calls === 1 ? { status: 503, body: {} } : { body: { spool: null, placed, color: null, place } },
    });
    render(<PrinterCard printer={printer({ slots: [prusa] })} />);
    await user.click(await screen.findByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("button", { name: /PLA/ })).toBeTruthy();
  });
});

describe("a printer that cannot say what is in its external holder, read again", () => {
  test("shows in its open details the spool another tab put there, once read again", async () => {
    const spool = (code: string) => ({
      code,
      color_name: "Yellow",
      material: "PLA",
      hex: "#F5F020",
      remaining_weight_grams: 800,
    });
    const api = fakeApi({
      "GET /api/filament/printer-slot": { body: { spool: null, placed: spool("YEL01"), color: null, place } },
    });
    jest.useFakeTimers();
    try {
      const user = userEvent.setup({ advanceTimers: jest.advanceTimersByTime });
      render(<PrinterCard printer={printer({ slots: [prusa] })} />);
      await user.click(await screen.findByRole("button", { name: /PLA/ }));
      expect(await screen.findByText(/YEL01/)).toBeTruthy();
      api.route("GET /api/filament/printer-slot", {
        body: { spool: null, placed: spool("YEL02"), color: null, place },
      });
      await act(async () => {
        jest.advanceTimersByTime(31_000);
      });
      expect(await screen.findByText(/YEL02/)).toBeTruthy();
    } finally {
      jest.useRealTimers();
    }
  });

  test("still shows the answer to a read that outlasts the time between reads", async () => {
    const placed = {
      code: "YEL01",
      color_name: "Yellow",
      material: "PLA",
      hex: "#F5F020",
      remaining_weight_grams: 800,
    };
    const answered = { body: { spool: null, placed, color: null, place } };
    let first: (reply: typeof answered) => void = () => {};
    let calls = 0;
    fakeApi({
      "GET /api/filament/printer-slot": () =>
        ++calls === 1 ? new Promise((resolve) => (first = resolve)) : new Promise(() => {}),
    });
    jest.useFakeTimers();
    try {
      render(<PrinterCard printer={printer({ slots: [prusa] })} />);
      await act(async () => {
        jest.advanceTimersByTime(31_000);
      });
      await act(async () => {
        first(answered);
      });
      expect(await screen.findByRole("button", { name: /PLA/ })).toBeTruthy();
    } finally {
      jest.useRealTimers();
    }
  });
});
