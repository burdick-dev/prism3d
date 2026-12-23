import { describe, expect, jest, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, render, screen, waitFor, within } from "../../../__tests__/as-member";
import { fakeApi } from "../../../__tests__/fake-api";
import { STREAM } from "../../../filament-events";
import { printer } from "../../__tests__/fixtures";
import type { Slot } from "../../data/printers";
import { PrinterCard } from "../printer-card";
import { spools } from "./assign-dialog-open";
import { stock } from "./spool-api";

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
const yellow = { code: "YEL01", color_name: "Yellow", material: "PLA", hex: "#F5F020", remaining_weight_grams: 799.6 };
const blue = { code: "BLU01", color_name: "Blue", material: "PETG", hex: "#1F4FBF", remaining_weight_grams: 0 };
const lookup = "GET /api/filament/printer-slot";
const review = "6f5aec64-3187-47b5-8efe-c9702547c37e";
const reply = (placed: typeof yellow | null) => ({
  body: { spool: null, placed, color: null, place, placement_review: review },
});
const readings = {
  "GET /api/filament/spools/YEL01": stock("YEL01", 799.6, "Yellow"),
  "GET /api/filament/spools/YEL02": stock("YEL02", 799.6, "Yellow"),
  "GET /api/filament/spools/BLU01": stock("BLU01", 0, "Blue"),
};
const details = () => within(screen.getByRole("region", { name: "Filament in External 1" }));
const openSpool = () => details().findByRole("link", { name: "Open spool →" });

describe("a printer that cannot say whether its external holder has filament", () => {
  test("explains how to fill an unassigned holder without claiming a sensor reading", async () => {
    fakeApi({ [lookup]: reply(null) });
    render(<PrinterCard printer={printer({ slots: [prusa] })} />);
    expect(await screen.findByRole("button", { name: /No spool assigned/ })).toBeTruthy();
    expect(
      screen.getByText("Assign a spool in Filament → Places. This printer does not report its filament."),
    ).toBeTruthy();
    expect(screen.queryByText("PLA")).toBeNull();
  });

  test("does not claim Empty while reading or on failure, and retries", async () => {
    const pending = Promise.withResolvers<{ status: number }>();
    const api = fakeApi({ [lookup]: () => pending.promise });
    render(<PrinterCard printer={printer({ slots: [{ ...prusa, remaining: 45 }] })} />);
    expect(screen.getByText("Checking…")).toBeTruthy();
    expect(screen.getByText("Reading your inventory.")).toBeTruthy();
    expect(screen.queryByText("Empty")).toBeNull();
    await act(async () => pending.resolve({ status: 503 }));
    expect(screen.queryByText("Empty")).toBeNull();
    api.route(lookup, reply(yellow));
    await userEvent.setup().click(await screen.findByRole("button", { name: "Try again" }));
    const holder = await screen.findByRole("button", { name: /Ext 1.*Yellow.*PLA.*800 g.*YEL01/ });
    expect(screen.getByText("From your inventory. This printer does not report its filament.")).toBeTruthy();
    expect(holder.textContent).toBe("Ext 1YellowPLA · 800 g · YEL01");
    await userEvent.setup().click(holder);
    expect(details().getByText(yellow.hex)).toBeTruthy();
    expect(details().queryByText("Remaining")).toBeNull();
  });

  test("stops offering assignment when the filament service no longer has a place for it", async () => {
    const api = fakeApi({ [lookup]: reply(null) });
    jest.useFakeTimers();
    try {
      render(<PrinterCard printer={printer({ slots: [prusa] })} />);
      expect(await screen.findByRole("button", { name: /No spool assigned/ })).toBeTruthy();
      api.route(lookup, {
        body: { spool: null, placed: null, color: null, place: null },
      });
      await act(async () => {
        jest.advanceTimersByTime(31_000);
      });
      await waitFor(() => expect(screen.queryByRole("button", { name: /No spool assigned/ })).toBeNull());
      expect(screen.queryByText("Empty")).toBeNull();
    } finally {
      jest.useRealTimers();
    }
  });

  test("shows a local assignment on the card and in the open details without waiting for events", async () => {
    const user = userEvent.setup();
    const api = fakeApi({
      ...readings,
      [lookup]: reply(null),
      "GET /api/filament/spools": { body: spools },
      "PUT /api/filament/spools/YEL01/place": { body: {} },
    });
    render(<PrinterCard printer={printer({ slots: [prusa] })} />);
    await user.click(await screen.findByRole("button", { name: /No spool assigned/ }));
    await user.click(details().getByRole("button", { name: "Assign a spool…" }));
    expect(screen.getByText("No spool assigned.")).toBeTruthy();
    await user.click(await screen.findByRole("radio", { name: /YEL01/ }));
    api.route(lookup, reply(yellow));
    await user.click(screen.getByRole("button", { name: "Assign" }));
    expect(await screen.findByRole("button", { name: /PLA.*YEL01/ })).toBeTruthy();
    expect((await openSpool()).getAttribute("href")).toBe("/filament/spools/YEL01");
    expect(api.sent("PUT", "/api/filament/spools/YEL01/place")[0]?.headers.get("X-Filament-Placement-Review")).toBe(
      review,
    );
  });
});

test("keeps an open holder in sync with Places, including removal, reset and reconnect", async () => {
  const api = fakeApi({ ...readings, [lookup]: reply(yellow) });
  const stream = api.stream(STREAM);
  render(<PrinterCard printer={printer({ slots: [prusa] })} />);
  await userEvent.setup().click(await screen.findByRole("button", { name: /PLA/ }));
  expect((await openSpool()).getAttribute("href")).toBe("/filament/spools/YEL01");
  api.route(lookup, reply(blue));
  await act(async () => stream.send("spools", { ids: ["BLU01"] }));
  expect(await screen.findByRole("button", { name: /Blue.*PETG.*0 g.*BLU01/ })).toBeTruthy();
  expect(details().getByText(blue.hex)).toBeTruthy();
  await waitFor(async () => expect((await openSpool()).getAttribute("href")).toBe("/filament/spools/BLU01"));
  expect(screen.queryByText(/YEL01/)).toBeNull();
  api.route(lookup, reply(null));
  await act(async () => stream.send("places", {}));
  expect(screen.getByRole("button", { name: /No spool assigned/ })).toBeTruthy();
  expect(details().getByRole("heading", { name: "No spool assigned" })).toBeTruthy();
  expect(details().getByText("No spool is assigned to it.")).toBeTruthy();
  api.route(lookup, reply(yellow));
  await act(async () => stream.send("reset", {}));
  expect((await openSpool()).getAttribute("href")).toBe("/filament/spools/YEL01");
  await act(async () => stream.drop());
  api.route(lookup, reply(blue));
  await act(async () => stream.open());
  await waitFor(async () => expect((await openSpool()).getAttribute("href")).toBe("/filament/spools/BLU01"));
});

test("an event supersedes a pending read; a failed refresh never leaves an empty claim", async () => {
  const pending = Promise.withResolvers<ReturnType<typeof reply>>();
  const api = fakeApi({ [lookup]: () => pending.promise });
  const stream = api.stream(STREAM);
  render(<PrinterCard printer={printer({ slots: [prusa] })} />);
  api.route(lookup, reply(null));
  await act(async () => stream.open());
  expect(await screen.findByRole("button", { name: /No spool assigned/ })).toBeTruthy();
  await act(async () => pending.resolve(reply(yellow)));
  expect(screen.queryByText(/YEL01/)).toBeNull();
  api.route(lookup, { status: 502 });
  await act(async () => stream.send("spools", {}));
  expect(screen.queryByText("Empty")).toBeNull();
  expect(screen.queryByText("No spool assigned")).toBeNull();
  expect(screen.getByRole("button", { name: "Try again" })).toBeTruthy();
});

test("a failed refresh marks the last assignment stale until retry updates the card and details", async () => {
  const api = fakeApi({ ...readings, [lookup]: reply(yellow) });
  const stream = api.stream(STREAM);
  render(<PrinterCard printer={printer({ slots: [prusa] })} />);
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: /YEL01/ }));
  api.route(lookup, { status: 503 });
  await act(async () => stream.send("places", {}));
  expect(screen.getByText(/Spool may be out of date/)).toBeTruthy();
  expect((await openSpool()).getAttribute("href")).toBe("/filament/spools/YEL01");
  api.route(lookup, reply(blue));
  await user.click(screen.getByRole("button", { name: "Try again" }));
  await user.click(await screen.findByRole("button", { name: /BLU01/ }));
  expect(details().getByRole("heading", { name: "Blue" })).toBeTruthy();
  expect(screen.queryByText(/out of date/)).toBeNull();
});

describe("a printer that cannot say what is in its external holder, read again", () => {
  test("shows in its open details the spool another tab put there, once read again", async () => {
    const api = fakeApi({ ...readings, [lookup]: reply(yellow) });
    jest.useFakeTimers();
    try {
      const user = userEvent.setup({ advanceTimers: jest.advanceTimersByTime });
      render(<PrinterCard printer={printer({ slots: [prusa] })} />);
      await user.click(await screen.findByRole("button", { name: /PLA/ }));
      expect((await openSpool()).getAttribute("href")).toBe("/filament/spools/YEL01");
      api.route(lookup, reply({ ...yellow, code: "YEL02" }));
      await act(async () => {
        jest.advanceTimersByTime(31_000);
      });
      await waitFor(async () => expect((await openSpool()).getAttribute("href")).toBe("/filament/spools/YEL02"));
    } finally {
      jest.useRealTimers();
    }
  });

  test("still shows the answer to a read that outlasts the time between reads", async () => {
    const answered = reply(yellow);
    let first: (reply: typeof answered) => void = () => {};
    let calls = 0;
    fakeApi({
      [lookup]: () => (++calls === 1 ? new Promise((resolve) => (first = resolve)) : new Promise(() => {})),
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
