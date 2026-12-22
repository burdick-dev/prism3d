import { expect, jest, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import { inComposition } from "../../../__tests__/lit-document";
import { STREAM } from "../../../filament-events";
import { genericModel, printer } from "../../__tests__/fixtures";
import { workshop } from "../../__tests__/workshop-api";
import { STREAM as PRINTERS } from "../../data/changes";
import { noDetails } from "../../data/details";
import { WorkshopScreen } from "../../screen";
import { PrinterCard } from "../printer-card";

const path = "/api/filament/printer-slot";
const place = { code: "place-g", name: "Workshop External", position: null };
const placed = { code: "SEA01", material: "PLA", color_name: "Sea", hex: "#226688", remaining_weight_grams: 523 };
const absent = { body: { place: null, placed: null, spool: null } };
const assigned = { body: { place, placed, spool: null } };
const empty = { body: { place, placed: null, spool: null } };
const generic = printer({ model: genericModel, name: "Workshop", id: "generic" });
const external = { index: 1, external: true, holder: "external", loaded: false, color: null, material: null };

test("a printer-reported holder is not called empty without an installed inventory", async () => {
  await inComposition({ installed: [], elements: [] }, async () => {
    render(<PrinterCard printer={printer({ slots: [{ ...external, unreported: true }] })} />);
    await screen.findByRole("status", { name: "Filament not installed" });
    expect(screen.queryByRole("button", { name: /assign.*spool/i })).toBeNull();
  });
});

test("a generic printer only gains a holder once Places confirms it and loses it again when removed", async () => {
  const api = fakeApi({ [`GET ${path}`]: absent });
  const events = api.stream(STREAM);
  render(<PrinterCard printer={generic} />);
  expect(screen.queryByText("Empty")).toBeNull();
  await act(async () => events.open());
  expect(screen.queryByRole("heading", { name: "Filament" })).toBeNull();
  api.route(`GET ${path}`, { status: 500 });
  await act(async () => events.send("reset", {}));
  expect(screen.queryByRole("heading", { name: "Filament" })).toBeNull();
  api.route(`GET ${path}`, assigned);
  await act(async () => events.send("places", {}));
  expect(await screen.findByRole("button", { name: /Sea.*PLA.*523 g.*SEA01/ })).toBeTruthy();
  expect(Object.fromEntries(new URLSearchParams(nth(api.sent("GET", path), 0).query))).toEqual({
    printer: generic.id,
    holder: "external",
  });
  api.route(`GET ${path}`, absent);
  await act(async () => events.send("places", {}));
  expect(screen.queryByRole("heading", { name: "Filament" })).toBeNull();
});

test("one stream follows expanded holders only and closing the last leaves printer changes working", async () => {
  const second = printer({ name: "Core", id: "core", slots: [{ ...external, unreported: true }] });
  const api = workshop([{ ...generic, slots: [] }, second]);
  api.route(`GET ${path}`, empty);
  const events = api.stream(STREAM);
  const printers = api.stream(PRINTERS);
  const user = userEvent.setup();
  const view = render(<WorkshopScreen />);
  const card = within(await screen.findByRole("article", { name: generic.name }));
  await card.findByRole("button", { name: /No spool assigned/ });
  expect(events.opened()).toBe(1);
  expect(printers.opened()).toBe(1);
  await user.click(card.getByRole("button", { name: /Hide details/ }));
  expect(events.opened()).toBe(1);
  api.route(`GET ${path}`, assigned);
  await act(async () => events.send("spools", {}));
  expect(await screen.findByRole("button", { name: /SEA01/ })).toBeTruthy();
  expect(card.queryByText(/SEA01/)).toBeNull();
  await user.click(screen.getByRole("button", { name: "Hide details, Core" }));
  expect(events.opened()).toBe(0);
  expect(printers.opened()).toBe(1);
  await act(async () => printers.send("printer", { ...second, name: "Core renamed" }));
  expect(await screen.findByRole("article", { name: "Core renamed" })).toBeTruthy();
  view.unmount();
  expect(printers.opened()).toBe(0);
});

test("unit reports and normal external sensors, even explicitly empty ones, are authoritative", () => {
  const api = fakeApi({ [`GET ${path}`]: assigned });
  const events = api.stream(STREAM);
  const units = [{ name: "AMS", id: 0, temperature: null, humidity: null }];
  const loaded = { ...external, index: 2, loaded: true, material: "ABS", remaining: 74 };
  render(
    <>
      <PrinterCard printer={printer({ slots: [external, loaded] })} />
      <PrinterCard printer={printer({ id: "2", slots: [], details: { ...noDetails, units } })} />
    </>,
  );
  expect(screen.getByText("Empty")).toBeTruthy();
  expect(screen.getByRole("button", { name: /ABS.*74%/ })).toBeTruthy();
  expect(events.opened()).toBe(0);
  expect(api.sent("GET", path)).toEqual([]);
});

test("a mixed report looks up only the manual holder, even when inventory lacks catalog details", async () => {
  const api = fakeApi({
    [`GET ${path}`]: {
      body: { place, spool: null, placed: { ...placed, material: null, hex: null, color_name: null } },
    },
  });
  const manual = { ...external, index: 2, holder: "external:2", unreported: true };
  render(<PrinterCard printer={printer({ slots: [external, manual] })} />);
  expect(await screen.findByRole("button", { name: /Ext 2.*523 g.*SEA01/ })).toBeTruthy();
  expect(screen.getByText("Empty")).toBeTruthy();
  expect(new URLSearchParams(nth(api.sent("GET", path), 0).query).get("holder")).toBe("external:2");
});

test("polls when the stream drops, not while connected or after unmount", async () => {
  const api = fakeApi({ [`GET ${path}`]: empty });
  const events = api.stream(STREAM);
  jest.useFakeTimers();
  try {
    const view = render(<PrinterCard printer={generic} />);
    await act(async () => events.open());
    expect(await screen.findByRole("button", { name: /No spool assigned/ })).toBeTruthy();
    api.route(`GET ${path}`, assigned);
    await act(async () => events.send("drying", {}));
    await act(async () => jest.advanceTimersByTime(31_000));
    expect(screen.queryByText(/SEA01/)).toBeNull();
    await act(async () => events.drop());
    await act(async () => jest.advanceTimersByTime(31_000));
    expect(await screen.findByRole("button", { name: /SEA01/ })).toBeTruthy();
    view.unmount();
    expect(events.opened()).toBe(0);
    const reads = api.sent("GET", path).length;
    await act(async () => jest.advanceTimersByTime(31_000));
    expect(api.sent("GET", path)).toHaveLength(reads);
  } finally {
    jest.useRealTimers();
  }
});
