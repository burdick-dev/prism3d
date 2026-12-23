import { afterEach, expect, test } from "bun:test";
import { fireEvent, waitFor } from "@testing-library/dom";
import { noDetails } from "../../../fleet-data/details";
import { bambu, cleanReadings, input, mount, openPanel, openSetter, printer, result } from "./fixture";

afterEach(cleanReadings);

const duct = { ...noDetails, air_duct: { mode: 0, modes: [0, 1] } };

test("a fan may be changed even while the print sets its speed", async () => {
  const shown = printer({ job_state: "printing" });
  const view = mount(shown);
  const { panel, setter, form } = await openSetter(view, /^Part/, "Part fan", "speed");
  expect(panel.getByText("Auto · set by the print").textContent).toBe("Auto · set by the print");
  const field = setter.getByRole<HTMLInputElement>("spinbutton", { name: "Fan speed in percent" });
  expect(field.value).toBe("40");
  input(field, "98");
  fireEvent.click(setter.getByRole("button", { name: "Raise by 5%" }));
  await waitFor(() => expect(field.value).toBe("100"));
  input(field, "33.4");
  await setter.findByRole("button", { name: "Set to 33%" });
  fireEvent.submit(form);
  await waitFor(() => expect(view.screen.queryByRole("dialog") === null).toBe(true));
  expect(view.writes).toEqual([{ control: "set_fan", fan: "1", percent: 33 }]);
  expect(view.screen.getByRole("button", { name: "Part 40%" })).toHaveProperty("type", "button");
  view.element.printer = printer({ details: { ...noDetails, fans: [{ label: "Part", percent: 33, id: "1" }] } });
  expect(await view.screen.findByRole("button", { name: "Part 33%" })).toHaveProperty("type", "button");
});

test("a refused fan speed stays in its panel and can be retried", async () => {
  let refuse = true;
  const view = mount(printer(), {
    respond: () => (refuse ? result("out_of_range", 422) : new Response(null, { status: 204 })),
  });
  const { setter, form, fold } = await openSetter(view, /^Part/, "Part fan", "speed");
  input(setter.getByRole("spinbutton"), "101");
  await setter.findByRole("button", { name: "Set to 101%" });
  fireEvent.submit(form);
  expect((await setter.findByRole("alert")).getAttribute("data-error")).toBe("fanOutOfRange");
  fireEvent.click(setter.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(view.screen.queryByRole("form") === null).toBe(true));
  refuse = false;
  fireEvent.click(fold);
  const retry = await view.screen.findByRole("form", { name: "Set speed" });
  expect(view.screen.getByRole("spinbutton")).toHaveProperty("value", "40");
  expect(view.screen.queryByRole("alert")).toBeNull();
  fireEvent.click(view.screen.getByRole("button", { name: "75%" }));
  await view.screen.findByRole("button", { name: "Set to 75%" });
  fireEvent.submit(retry);
  await waitFor(() => expect(view.screen.queryByRole("dialog") === null).toBe(true));
  expect(view.writes).toEqual([
    { control: "set_fan", fan: "1", percent: 101 },
    { control: "set_fan", fan: "1", percent: 75 },
  ]);
});

test("a firmware-operated fan has its own history series and no speed setter", async () => {
  const view = mount(printer({ details: { ...duct, fans: [{ label: "Auxiliary 2", percent: 100 }] } }), {
    control: false,
  });
  const { panel } = await openPanel(view, /^Auxiliary 2 100% auto/, "Auxiliary 2 fan");
  await waitFor(() => expect(view.publications.at(-1)?.node.getAttribute("series")).toBe("fan:Auxiliary 2"));
  expect(view.publications.at(-1)?.node.getAttribute("unit")).toBe("%");
  expect(panel.queryByRole("button", { name: "Details" })).toBeNull();
  expect(panel.queryByRole("form")).toBeNull();
  expect(view.screen.queryByRole("group", { name: "Air duct" })).toBeNull();
});

test("a view-only card does not offer its settable fan or duct controls", async () => {
  const view = mount(printer({ details: { ...duct, fans: [{ label: "Part", percent: 40, id: "1" }] } }), {
    control: false,
  });
  const { panel } = await openPanel(view, /^Part/, "Part fan");
  expect(panel.queryByRole("button", { name: "Details" })).toBeNull();
  expect(view.screen.queryByRole("group", { name: "Air duct" })).toBeNull();
});

test("a duct with no fans keeps its known and unfamiliar modes and never writes the current one", async () => {
  const view = mount(printer({ details: { ...duct, air_duct: { mode: 0, modes: [0, 1, 2] } } }));
  const cooling = await view.screen.findByRole<HTMLButtonElement>("button", {
    name: "Air duct: Cooling",
    pressed: true,
  });
  const heating = view.screen.getByRole<HTMLButtonElement>("button", { name: "Air duct: Heating", pressed: false });
  expect(view.screen.getByRole("button", { name: "Air duct: mode 2", pressed: false })).toHaveProperty(
    "type",
    "button",
  );
  cooling.click();
  heating.click();
  await waitFor(() => expect(view.writes).toEqual([{ control: "set_air_duct", mode: 1 }]));
  expect(view.screen.queryByRole("region", { name: "Toolheads" })).toBeNull();
});

test("the print lock keeps both duct choices focusable with a described reason", async () => {
  const view = mount(printer({ job_state: "printing", details: duct }));
  const heating = await view.screen.findByRole<HTMLButtonElement>("button", { name: "Air duct: Heating" });
  heating.focus();
  expect(view.document.activeElement).toBe(heating);
  expect(heating.disabled).toBe(false);
  expect(heating.getAttribute("aria-disabled")).toBe("true");
  const description = heating.getAttribute("aria-describedby");
  const reason = description ? view.document.getElementById(description) : null;
  expect(reason?.textContent?.trim().length ?? 0).toBeGreaterThan(0);
  heating.click();
  expect(view.writes).toEqual([]);
});

test("a duct waits for the reply, keeps the reported mode on refusal, and updates from telemetry", async () => {
  const pending = Promise.withResolvers<Response>();
  const view = mount(printer({ details: duct }), { respond: () => pending.promise });
  const heat = await view.screen.findByRole<HTMLButtonElement>("button", { name: "Air duct: Heating" });
  heat.click();
  await waitFor(() => expect(heat.disabled).toBe(true));
  expect(view.writes).toEqual([{ control: "set_air_duct", mode: 1 }]);
  pending.resolve(result("printing", 409));
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("airDuctIdleOnly");
  expect(heat.getAttribute("aria-pressed")).toBe("false");
  expect(heat.disabled).toBe(false);
  view.element.printer = printer({ details: { ...duct, air_duct: { mode: 1, modes: [0, 1] } } });
  await waitFor(() => expect(heat.getAttribute("aria-pressed")).toBe("true"));
});

test("the chamber switch names an unfamiliar mode and only switches to a supported alternative", async () => {
  const view = mount(
    printer({
      chamber_temp: 41,
      details: { ...duct, air_duct: { mode: 2, modes: [1] } },
    }),
  );
  const { panel } = await openPanel(view, /^Chamber/, "Chamber");
  fireEvent.click(panel.getByRole("button", { name: "Details" }));
  const change = await panel.findByRole<HTMLButtonElement>("button", { name: "Air duct: Mode 2" });
  expect(change.title).toBe("Switch to Recirculate");
  change.click();
  await waitFor(() => expect(view.writes).toEqual([{ control: "set_air_duct", mode: 1 }]));
  expect(change.getAttribute("aria-label")).toBe("Air duct: Mode 2");
  view.element.printer = printer({ chamber_temp: 41, details: { ...duct, air_duct: { mode: 1, modes: [1] } } });
  expect(await panel.findByRole("button", { name: "Air duct: Recirculate" })).toHaveProperty("disabled", true);
});

test("the chamber switch explains a print lock on activation without writing", async () => {
  const view = mount(printer({ chamber_temp: 41, job_state: "printing", details: duct }));
  const { panel } = await openPanel(view, /^Chamber/, "Chamber");
  fireEvent.click(panel.getByRole("button", { name: "Details" }));
  fireEvent.click(await panel.findByRole("button", { name: "Air duct: Exhaust" }));
  expect((await panel.findByRole("alert")).getAttribute("data-error")).toBe("airDuctIdleOnly");
  expect(view.writes).toEqual([]);
});

test("reported Bambu Developer Mode Off overrides manual control while retaining monitoring details", async () => {
  const view = mount(
    printer({
      model: bambu,
      developer_mode: "off",
      bambu_controls: "manual",
      settable: ["chamber"],
      chamber_temp: 41,
      details: duct,
    }),
    { edit: true },
  );
  const { panel } = await openPanel(view, /^Chamber/, "Chamber");
  expect(panel.getByRole("note", { name: "Monitoring only" }).getAttribute("aria-label")).toBe("Monitoring only");
  fireEvent.click(panel.getByRole("button", { name: "Details" }));
  expect(await panel.findByRole("button", { name: "Air duct: Exhaust" })).toHaveProperty("disabled", true);
  expect(panel.queryByRole("form")).toBeNull();
  const requests: unknown[] = [];
  view.element.addEventListener("printers-readings-edit", (event) => {
    if (event instanceof CustomEvent) requests.push(event.detail);
  });
  fireEvent.click(panel.getByRole("button", { name: "Open Edit printer" }));
  expect(requests).toEqual([{ printerId: "1" }]);
  expect(view.writes).toEqual([]);
});

test.each([
  { developer_mode: "unverified", bambu_controls: "manual" },
  { developer_mode: "on", bambu_controls: "verified" },
] as const)("a $bambu_controls Bambu chamber uses explicitly manual air duct and heater commands", async (access) => {
  const view = mount(printer({ model: bambu, settable: ["chamber"], chamber_temp: 41, details: duct, ...access }));
  const { panel, setter, form } = await openSetter(view, /^Chamber/, "Chamber", "temperature");
  fireEvent.click(panel.getByRole("button", { name: "Air duct: Exhaust" }));
  fireEvent.click(setter.getByRole("button", { name: "45°" }));
  await setter.findByRole("button", { name: "Heat to 45°" });
  fireEvent.submit(form);
  await waitFor(() => expect(view.screen.queryByRole("dialog") === null).toBe(true));
  expect(view.writes).toEqual([
    { control: "set_air_duct", mode: 1, automatic: false },
    { control: "set_temperature", heater: "chamber", target: 45, automatic: false },
  ]);
});
