import { afterEach, expect, jest, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { noDetails } from "../../../fleet-data/details";
import type { PrusaLink } from "../../../fleet-data/prusa-links";
import { cleanReadings, mount, nozzle, openPanel, openSetter, personal, printer } from "./fixture";

afterEach(cleanReadings);

test("the next panel closes the previous one, and both the tile and the close button dismiss it", async () => {
  const view = mount(printer());
  await openPanel(view, /^Nozzle/, "Nozzle");
  const { panel, trigger } = await openPanel(view, /^Part/, "Part fan");
  expect(view.screen.queryByRole("dialog", { name: "Nozzle" })).toBeNull();
  fireEvent.click(panel.getByRole("button", { name: "Close" }));
  await waitFor(() => expect(view.screen.queryByRole("dialog") === null).toBe(true));
  expect(view.document.activeElement).toBe(trigger);
  await openPanel(view, /^Part/, "Part fan");
  trigger.click();
  await waitFor(() => expect(view.screen.queryByRole("dialog") === null).toBe(true));
});

test("Escape and a click outside close the anchored panel", async () => {
  const view = mount(printer());
  const { trigger, panel } = await openPanel(view, /^Nozzle/, "Nozzle");
  fireEvent.keyDown(panel.getByRole("button", { name: "Close" }), { key: "Escape" });
  await waitFor(() => expect(view.screen.queryByRole("dialog") === null).toBe(true));
  expect(view.document.activeElement).toBe(trigger);
  await openPanel(view, /^Nozzle/, "Nozzle");
  fireEvent.mouseDown(view.screen.getByRole("heading", { name: "Temperatures" }));
  await waitFor(() => expect(view.screen.queryByRole("dialog") === null).toBe(true));
});

test("a late reply cannot close a reopened panel, which keeps showing the live value", async () => {
  const pending = Promise.withResolvers<Response>();
  const view = mount(printer(), { respond: () => pending.promise });
  const { setter, form } = await openSetter(view, /^Nozzle/, "Nozzle", "temperature");
  fireEvent.click(setter.getByRole("button", { name: "ABS · 255°" }));
  await setter.findByRole("button", { name: "Heat to 255°" });
  fireEvent.submit(form);
  await waitFor(() => expect(form.getAttribute("aria-busy")).toBe("true"));
  await openPanel(view, /^Bed/, "Bed");
  const reopened = await openPanel(view, /^Nozzle/, "Nozzle");
  pending.resolve(new Response(null, { status: 204 }));
  view.element.printer = printer({ toolheads: [{ label: "T1", temperature: 120, active: true, target: 0, nozzle }] });
  expect((await reopened.panel.findByText("120°")).textContent).toBe("120°");
  expect(view.screen.getByRole("dialog", { name: "Nozzle" })).toHaveProperty("open", true);
});

test("loading history can fail without preventing the local reading or heater controls", async () => {
  const view = mount(printer(), { history: false });
  const { panel, setter } = await openSetter(view, /^Nozzle/, "Nozzle", "temperature");
  expect((await panel.findByRole("alert")).tagName).toBe("P");
  expect(setter.getByRole("spinbutton")).toHaveProperty("value", "0");
});

test("changing the printer removes the previous printer's open panel and history binding", async () => {
  const view = mount(printer());
  await openPanel(view, /^Nozzle/, "Nozzle");
  view.element.printer = printer({ id: "other-printer" });
  await waitFor(() => expect(view.screen.queryByRole("dialog") === null).toBe(true));
  await openPanel(view, /^Nozzle/, "Nozzle");
  await waitFor(() => expect(view.publications.at(-1)?.node.getAttribute("printer-id")).toBe("other-printer"));
});

test("an unrelated bed sample leaves fan controls and a nozzle draft in place", async () => {
  const view = mount(printer());
  const { setter } = await openSetter(view, /^Nozzle/, "Nozzle", "temperature");
  const fan = view.screen.getByRole("button", { name: "Part 40%" });
  const fans = view.screen.getByRole("region", { name: "Fans" });
  fireEvent.click(setter.getByRole("button", { name: "ABS · 255°" }));
  const field = await setter.findByRole<HTMLInputElement>("spinbutton", { name: "Temperature in degrees" });
  const mutations: MutationRecord[] = [];
  const observer = new MutationObserver((records) => mutations.push(...records));
  observer.observe(fans, { attributes: true, characterData: true, childList: true, subtree: true });
  try {
    view.element.printer = printer({ bed_temp: 32 });
    expect(await view.screen.findByRole("button", { name: /^Bed 32°/ })).toHaveProperty("type", "button");
    expect(view.screen.getByRole("button", { name: "Part 40%" })).toBe(fan);
    expect([...mutations, ...observer.takeRecords()]).toEqual([]);
    expect(setter.getByRole("spinbutton")).toBe(field);
    expect(field.value).toBe("255");
  } finally {
    observer.disconnect();
  }
});

test("an offline printer shows no live value or controls, only the last heater readings", async () => {
  const view = mount(printer({ status: "unavailable", nozzle_temp: 200, toolheads: [] }));
  const shown = within(await view.screen.findByRole("region", { name: "Temperatures" }));
  expect(shown.getAllByText("No reading")).toHaveLength(2);
  expect(shown.getByText("200°").getAttribute("title")).toBe("200°");
  expect(shown.queryByRole("button")).toBeNull();
  expect(view.screen.queryByRole("region", { name: "Fans" })).toBeNull();
});

test("a printer without readings renders no empty sections", async () => {
  const view = mount(printer({ toolheads: [], bed_temp: null, details: noDetails }));
  await view.element.updateComplete;
  expect(view.screen.queryAllByRole("region")).toEqual([]);
  expect(view.screen.queryAllByRole("button")).toEqual([]);
});

test("personal Prusa snapshots are static temperatures, even when the viewer is an operator", async () => {
  const view = mount(undefined);
  view.element.personal = personal();
  const shown = within(await view.screen.findByRole("region", { name: "Temperatures" }));
  expect(shown.getByText("26°").textContent).toBe("26°");
  expect(shown.getByText("23°").textContent).toBe("23°");
  expect(shown.queryByRole("button")).toBeNull();
  expect(view.publications).toEqual([]);
});

test("a linked target supplements the local reading, but history and control identity stay local", async () => {
  const local = printer({ toolheads: [], bed_temp: 48, details: { ...noDetails, bed_target: null } });
  const link: PrusaLink = {
    local,
    cloud: personal(),
    fresh: true,
    extra: {
      fields: ["Bed target", "Nozzle temperature"],
      hardware: [],
      targets: new Map([["Bed", 60]]),
      missing: [{ label: "Nozzle", value: 26 }],
    },
  };
  const view = mount({ ...local, id: "display-only" });
  view.element.link = link;
  const { panel, form, setter } = await openSetter(view, /^Bed 48°/, "Bed", "temperature");
  expect(panel.getByText("60°").textContent).toBe("60°");
  await waitFor(() => expect(view.publications.at(-1)?.node.getAttribute("printer-id")).toBe("1"));
  expect(view.screen.queryByRole("button", { name: /^Nozzle/ })).toBeNull();
  expect(setter.getByRole("spinbutton")).toHaveProperty("value", "0");
  fireEvent.click(setter.getByRole("button", { name: "PETG 75°" }));
  await setter.findByRole("button", { name: "Heat to 75°" });
  fireEvent.submit(form);
  await waitFor(() => expect(view.writes).toEqual([{ control: "set_temperature", heater: "bed", target: 75 }]));
});

test("an expired linked snapshot shows when the printer was last seen without a live control", async () => {
  const local = printer({ status: "unavailable" });
  const cloud = personal();
  const view = mount(undefined);
  view.element.personal = cloud;
  view.element.link = { local, cloud, fresh: false, lastCloud: 1_735_693_323 };
  const shown = within(await view.screen.findByRole("region", { name: "Temperatures" }));
  expect(shown.getAllByText("No reading")).toHaveLength(2);
  expect(shown.queryByRole("button")).toBeNull();
});

test("the U1 nozzle strip keeps fixed toolhead positions when some diameters are unavailable", async () => {
  const view = mount(
    printer({
      toolheads: [
        { label: "T3", temperature: null, target: null, active: false, nozzle: { ...nozzle, diameter: 0.6 } },
      ],
    }),
  );
  const list = within(await view.screen.findByRole("list", { name: "Nozzle diameters" }));
  expect(list.getAllByRole("listitem").map((row) => row.textContent?.replace(/\s+/g, " ").trim())).toEqual([
    "T1 not reported",
    "T2 not reported",
    "T3 0.6 mm",
    "T4 not reported",
  ]);
});

function rack() {
  return printer({
    details: {
      ...noDetails,
      nozzles: [
        { label: "1", diameter: 0.4, active: false, color: null, status: "docked", info: nozzle },
        {
          label: "2",
          diameter: 0.4,
          active: true,
          color: "#D9D9D6",
          status: "in_use",
          info: {
            ...nozzle,
            wear: 128,
            serial: "20D06A611028206",
            filament: "Generic PETG",
            filament_color: "#D9D9D6",
          },
        },
      ],
    },
  });
}

test("rack nozzle details open on hover with the full serial and reported filament color", async () => {
  const view = mount(rack());
  const second = await view.screen.findByRole("button", { name: /^2 0.4 mm nozzle/ });
  fireEvent.mouseEnter(second);
  const details = within(await view.screen.findByRole("region", { name: "Nozzle Toolhead 2" }));
  expect(details.getByText("In use").textContent).toBe("In use");
  expect(details.getByText("128%").textContent).toBe("128%");
  expect(details.getByText("20D06A611028206").title).toBe("20D06A611028206");
  expect(details.getByText(", color #D9D9D6").textContent).toBe(", color #D9D9D6");
  fireEvent.mouseEnter(view.screen.getByRole("button", { name: /^Nozzle 38°/ }));
  expect(view.screen.queryByRole("dialog")).toBeNull();
});

test("an undescribed nozzle has no made-up facts and its removed rack does not reopen details", async () => {
  const view = mount(
    printer({
      details: {
        ...noDetails,
        nozzles: [
          { label: "1", diameter: null, color: null, active: false, status: "docked" },
          { label: "2", diameter: 0.4, color: null, active: true, info: nozzle },
        ],
      },
    }),
  );
  const first = await view.screen.findByRole<HTMLButtonElement>("button", { name: /^1 / });
  first.focus();
  const details = within(await view.screen.findByRole("region", { name: "Nozzle Toolhead 1" }));
  expect(details.queryAllByRole("definition")).toEqual([]);
  view.screen.getByRole("button", { name: /^Bed/ }).focus();
  await waitFor(() => expect(view.screen.queryByRole("region", { name: "Nozzle Toolhead 1" }) === null).toBe(true));
  fireEvent.click(first);
  await view.screen.findByRole("region", { name: "Nozzle Toolhead 1" });
  view.element.printer = printer({ details: noDetails });
  await waitFor(() => expect(view.screen.queryByRole("region", { name: "Toolheads" }) === null).toBe(true));
  view.element.printer = rack();
  expect((await view.screen.findByRole("button", { name: /^1 / })).getAttribute("aria-expanded")).toBe("false");
});

test("Escape dismisses hovered nozzle details without stealing focus, and a later mouse leave still closes", async () => {
  const view = mount(rack());
  const first = await view.screen.findByRole<HTMLButtonElement>("button", { name: /^1 0.4 mm nozzle/ });
  const elsewhere = view.screen.getByRole<HTMLButtonElement>("button", { name: /^Bed/ });
  elsewhere.focus();
  fireEvent.mouseEnter(first);
  await view.screen.findByRole("region", { name: "Nozzle Toolhead 1" });
  fireEvent.keyDown(elsewhere, { key: "Escape" });
  await waitFor(() => expect(view.screen.queryByRole("region", { name: "Nozzle Toolhead 1" }) === null).toBe(true));
  expect(view.document.activeElement).toBe(elsewhere);
  fireEvent.mouseEnter(first);
  await view.screen.findByRole("region", { name: "Nozzle Toolhead 1" });
  jest.useFakeTimers();
  try {
    fireEvent.mouseLeave(first);
    first.focus();
    jest.advanceTimersByTime(150);
    expect(first.getAttribute("aria-expanded")).toBe("true");
    fireEvent.mouseOver(elsewhere);
    jest.advanceTimersByTime(150);
    await Promise.resolve();
    expect(first.getAttribute("aria-expanded")).toBe("false");
  } finally {
    jest.useRealTimers();
  }
});
