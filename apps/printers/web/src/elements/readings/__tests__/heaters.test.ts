import { afterEach, expect, jest, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { noDetails } from "../../../fleet-data/details";
import type { PrinterError } from "../../../fleet-data/errors";
import { cleanReadings, input, mount, nozzle, openPanel, openSetter, printer, result } from "./fixture";

const fault: PrinterError = {
  category: "temperature",
  message: "temperature.heater_fault",
  heater: "T1",
  place: "heater",
  title: "Heater fault",
  detail: "Check the reported heater",
  level: "stop",
};

afterEach(async () => {
  jest.useRealTimers();
  await cleanReadings();
});

test("folds the heater details and setter under history requested for the actual toolhead", async () => {
  const view = mount(printer());
  const { panel } = await openPanel(view, /^Nozzle/, "Nozzle");
  await waitFor(() => expect(view.publications).toHaveLength(1));
  const placement = view.publications[0];
  if (!placement) throw new Error("History not placed");
  const { owner, tag, node } = placement;
  expect([
    owner,
    tag,
    node.getAttribute("printer-id"),
    node.getAttribute("series"),
    node.getAttribute("name"),
    node.getAttribute("unit"),
  ]).toEqual(["printers", "printers-history", "1", "T1", "Nozzle", "°"]);
  const fold = panel.getByRole("button", { name: "Details and Set temperature" });
  expect(node.compareDocumentPosition(fold) & Node.DOCUMENT_POSITION_FOLLOWING).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  expect(panel.queryByRole("form", { name: "Set temperature" })).toBeNull();
  fireEvent.click(fold);
  const setter = within(await panel.findByRole("form", { name: "Set temperature" }));
  expect(setter.getByRole("button", { name: "ABS · 255°", pressed: false }).getAttribute("aria-pressed")).toBe("false");
  const facts = panel.getAllByRole("definition").map((fact) => fact.textContent?.replace(/\s+/g, " ").trim());
  expect(facts).toEqual(["0.4 mm", "Hardened steel High flow", "ABS · Black ABS Black · slot 1"]);
});

test("uses the bed, chamber and unnamed nozzle series when no numbered toolhead is given", async () => {
  const view = mount(printer({ toolheads: [], nozzle_temp: 28, chamber_temp: 40 }));
  for (const [label, series] of [
    ["Nozzle", "nozzle"],
    ["Bed", "bed"],
    ["Chamber", "chamber"],
  ] as const) {
    await openPanel(view, new RegExp(`^${label}`), label);
    await waitFor(() => expect(view.publications.at(-1)?.node.getAttribute("series")).toBe(series));
    expect(view.publications.at(-1)?.node.getAttribute("name")).toBe(label);
  }
});

test("a loaded-material preset and stepper issue the explicit heater command and return focus", async () => {
  const view = mount(printer());
  const { setter, form, trigger } = await openSetter(view, /^Nozzle/, "Nozzle", "temperature");
  expect(setter.getByRole("spinbutton", { name: "Temperature in degrees" })).toHaveProperty("value", "0");
  fireEvent.click(setter.getByRole("button", { name: "ABS · 255°" }));
  fireEvent.click(setter.getByRole("button", { name: "Raise by 5°" }));
  await setter.findByRole("button", { name: "Heat to 260°" });
  fireEvent.submit(form);
  await waitFor(() => expect(view.screen.queryByRole("dialog") === null).toBe(true));
  expect(view.writes).toEqual([{ control: "set_temperature", heater: "T1", target: 260 }]);
  expect(view.document.activeElement).toBe(trigger);
});

test("bed temperature is offered from Off or room temperature, not a point between", async () => {
  const view = mount(printer({ bed_temp: 21, slots: [] }));
  const { setter } = await openSetter(view, /^Bed/, "Bed", "temperature");
  const field = setter.getByRole<HTMLInputElement>("spinbutton");
  expect(setter.getByRole("button", { name: "Off", pressed: true })).toHaveProperty("type", "button");
  expect(setter.getAllByRole("button", { pressed: false }).map((button) => button.textContent?.trim())).toEqual([
    "PLA 55°",
    "PETG 75°",
    "ABS 90°",
  ]);
  fireEvent.click(setter.getByRole("button", { name: "Raise by 5°" }));
  await waitFor(() => expect(field.value).toBe("25"));
  fireEvent.click(setter.getByRole("button", { name: "Lower by 5°" }));
  await waitFor(() => expect(field.value).toBe("0"));
  input(field, "5");
  await waitFor(() =>
    expect(setter.getAllByRole("note").map((note) => note.getAttribute("data-error"))).toEqual(["none", "belowFloor"]),
  );
  expect(setter.queryByRole("button", { name: "Cool to 5°" })).toBeNull();
});

test("while printing, a heater describes the idle lock and offers no form", async () => {
  const view = mount(printer({ job_state: "printing" }));
  const { panel } = await openPanel(view, /^Nozzle/, "Nozzle");
  fireEvent.click(panel.getByRole("button", { name: "Details and Set temperature" }));
  expect((await panel.findByRole("note")).getAttribute("data-error")).toBe("idleOnly");
  expect(panel.queryByRole("form")).toBeNull();
});

test("an unsupported heater stays readable with no setter", async () => {
  const view = mount(printer({ settable: [], chamber_temp: 41 }));
  const { panel } = await openPanel(view, /^Chamber/, "Chamber");
  expect(panel.getByText("41°").textContent).toBe("41°");
  expect(panel.queryByRole("form")).toBeNull();
  expect(panel.queryByRole("button", { name: /Details/ })).toBeNull();
});

test("a refusal remains in the panel and folding the form clears it and follows the latest target", async () => {
  const view = mount(printer(), { respond: () => result("out_of_range", 422) });
  const { panel, setter, form, fold } = await openSetter(view, /^Nozzle/, "Nozzle", "temperature");
  input(setter.getByRole("spinbutton"), "999");
  await setter.findByRole("button", { name: "Heat to 999°" });
  fireEvent.submit(form);
  expect((await setter.findByRole("alert")).getAttribute("data-error")).toBe("outOfRange");
  fireEvent.click(fold);
  view.element.printer = printer({ toolheads: [{ label: "T1", temperature: 38, active: true, target: 220, nozzle }] });
  await waitFor(() => expect(panel.queryByRole("form") === null).toBe(true));
  fireEvent.click(fold);
  expect((await panel.findByRole("spinbutton")).getAttribute("max")).toBe("300");
  expect(panel.getByRole("spinbutton")).toHaveProperty("value", "220");
  expect(panel.queryByRole("alert")).toBeNull();
});

test("turns off a faulty heater even when its target is unknown", async () => {
  const shown = printer({ details: { ...noDetails }, errors: [{ ...fault, heater: "bed" }] });
  const view = mount(shown);
  const { panel, form, setter } = await openSetter(view, /^Bed.*Heater fault/, "Bed", "temperature");
  expect(panel.getByRole("region", { name: "Heater fault" }).getAttribute("data-message")).toBe(fault.message);
  expect(setter.getByRole("note").getAttribute("data-error")).toBe("heaterFault");
  expect(setter.getAllByRole("button", { pressed: true }).map((button) => button.textContent?.trim())).toEqual(["Off"]);
  expect(setter.queryByRole("spinbutton")).toBeNull();
  expect(setter.getByRole("button", { name: "Turn off" })).toHaveProperty("type", "submit");
  fireEvent.submit(form);
  await waitFor(() => expect(view.screen.queryByRole("dialog") === null).toBe(true));
  expect(view.writes).toEqual([{ control: "set_temperature", heater: "bed", target: 0 }]);
});

test("a live heater fault discards the draft instead of reviving it when the fault clears", async () => {
  const view = mount(printer());
  const { panel, setter } = await openSetter(view, /^Nozzle/, "Nozzle", "temperature");
  fireEvent.click(setter.getByRole("button", { name: "ABS · 255°" }));
  await setter.findByRole("button", { name: "Heat to 255°" });
  view.element.printer = printer({ errors: [fault] });
  await panel.findByRole("region", { name: "Heater fault" });
  await waitFor(() => expect(setter.queryByRole("spinbutton") === null).toBe(true));
  view.element.printer = printer();
  expect(await setter.findByRole("spinbutton")).toHaveProperty("value", "0");
  expect(setter.queryByRole("button", { name: "Heat to 255°" })).toBeNull();
});

test("a heater fault keeps the printer's code visible beside the maker's reference link", async () => {
  const view = mount(
    printer({
      errors: [
        {
          ...fault,
          code: "H-505",
          link: "https://makers.invalid/help/h-505",
          link_label: "Heater troubleshooting",
        },
      ],
    }),
  );
  const { panel } = await openPanel(view, /^Nozzle/, "Nozzle");
  const message = within(panel.getByRole("region", { name: "Heater fault" }));
  expect(
    message.getByRole<HTMLAnchorElement>("link", { name: "Heater troubleshooting (opens the maker's page)" }).href,
  ).toBe("https://makers.invalid/help/h-505");
  expect(message.getByText("H-505").textContent).toBe("H-505");
});

test("a heater fault without a web reference shows the reported code as text", async () => {
  const view = mount(printer({ errors: [{ ...fault, code: "H-505", link: "file:///fixture" }] }));
  const { panel } = await openPanel(view, /^Nozzle/, "Nozzle");
  const message = within(panel.getByRole("region", { name: "Heater fault" }));
  expect(message.queryByRole("link")).toBeNull();
  expect(message.getByText("H-505").textContent?.trim()).toBe("H-505");
});

test("a newly reported printing state prevents submission even before the existing heater form redraws", async () => {
  const view = mount(printer());
  const { form, panel, setter } = await openSetter(view, /^Nozzle/, "Nozzle", "temperature");
  fireEvent.click(setter.getByRole("button", { name: "ABS · 255°" }));
  await setter.findByRole("button", { name: "Heat to 255°" });
  view.element.printer = printer({ job_state: "printing" });
  fireEvent.submit(form);
  await waitFor(() => expect(panel.getByRole("note").getAttribute("data-error")).toBe("idleOnly"));
  expect(view.writes).toEqual([]);
});

test("the active tool stays named with and without a reported target", async () => {
  const dual = (target: number | null) =>
    printer({
      settable: ["Left", "Right"],
      toolheads: [
        { label: "Left", temperature: 30, target: 0, active: false },
        { label: "Right", temperature: 221, target, active: true },
      ],
    });
  const view = mount(dual(225));
  const right = await view.screen.findByRole("button", { name: "Right 221° active · → 225°" });
  expect(right.getAttribute("aria-expanded")).toBe("false");
  view.element.printer = dual(null);
  expect(await view.screen.findByRole("button", { name: "Right 221° active" })).toBe(right);
});

test("a tile marks a target reached only if it saw the heater approach it, for one minute", async () => {
  const at = (temperature: number) => printer({ toolheads: [{ label: "T1", temperature, target: 220, active: true }] });
  const view = mount(at(220));
  const tile = await view.screen.findByRole("button", { name: "Nozzle 220° at 220°" });
  jest.useFakeTimers();
  view.element.printer = at(180);
  await view.element.updateComplete;
  expect(view.screen.getByRole("button", { name: "Nozzle 180° → 220°" })).toBe(tile);
  view.element.printer = at(219.5);
  await view.element.updateComplete;
  expect(view.screen.getByRole("button", { name: "Nozzle 220° at 220° ✓" })).toBe(tile);
  jest.advanceTimersByTime(60_000);
  await Promise.resolve();
  expect(view.screen.getByRole("button", { name: "Nozzle 220° at 220°" })).toBe(tile);
});
