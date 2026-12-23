import { expect, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { type Motion, noDetails } from "../../../fleet-data/details";
import type { Printer } from "../../../fleet-data/printers";
import { bambu, controlWrite, mount, printer, status } from "./fixture";

const homed: Motion = { homed: "xyz", can_extrude: false, extrude_from: 170, steps: [1, 10, 50] };
const moving = (motion: Motion | null = homed, changes: Partial<Printer> = {}) =>
  printer({ details: { ...noDetails, motion }, ...changes });

async function open(view: ReturnType<typeof mount>) {
  const trigger = await view.screen.findByRole("button", { name: "Move" });
  fireEvent.click(trigger);
  const node = await view.screen.findByRole("dialog", { name: "Move the toolhead" });
  return { trigger, panel: within(node) };
}

test("only a live idle printer with reported motion offers Move", async () => {
  const view = mount(moving(homed, { job_state: "printing" }));
  for (const current of [
    moving(homed, { job_state: "paused" }),
    moving(null),
    moving(homed, { status: "unavailable" }),
  ]) {
    await view.card.updateComplete;
    expect(view.screen.queryByRole("button", { name: "Move" })).toBeNull();
    view.card.printer = current;
  }
  await view.card.updateComplete;
  expect(view.screen.queryByRole("button", { name: "Move" })).toBeNull();
  expect(view.writes()).toEqual([]);
});

test("Home is offered before the axes are homed; arrows unlock only when the printer reports homing", async () => {
  const view = mount(moving({ ...homed, homed: "" }), { [controlWrite]: () => status(204) });
  const { panel } = await open(view);
  for (const name of ["X plus", "X minus", "Y plus", "Y minus", "Z up", "Z down"]) {
    expect(panel.getByRole<HTMLButtonElement>("button", { name }).disabled).toBe(true);
  }
  expect(panel.getByRole<HTMLButtonElement>("button", { name: "Home" }).disabled).toBe(false);
  fireEvent.click(panel.getByRole("button", { name: "Home" }));
  await waitFor(() => expect(view.sent(controlWrite)).toEqual([{ control: "home" }]));
  expect(panel.getByRole<HTMLButtonElement>("button", { name: "X plus" }).disabled).toBe(true);
  view.card.printer = moving();
  await view.card.updateComplete;
  expect(panel.getByRole<HTMLButtonElement>("button", { name: "X plus" }).disabled).toBe(false);
});

test("each arrow sends one signed move with the selected reported step", async () => {
  const view = mount(moving(), { [controlWrite]: () => status(204) });
  const { panel } = await open(view);
  const steps = within(panel.getByRole("group", { name: "Step (mm)" }));
  expect(steps.getByRole("button", { name: "10", pressed: true })).toBeTruthy();
  const commands = [
    { name: "Z up", step: "10", axis: "z", distance: 10 },
    { name: "X minus", step: "1", axis: "x", distance: -1 },
    { name: "Y plus", step: "50", axis: "y", distance: 50 },
  ];
  for (const [index, { name, step, axis, distance }] of commands.entries()) {
    fireEvent.click(steps.getByRole("button", { name: step }));
    await steps.findByRole("button", { name: step, pressed: true });
    const arrow = panel.getByRole("button", { name });
    fireEvent.click(arrow);
    await waitFor(() => expect(view.sent(controlWrite)).toHaveLength(index + 1));
    await waitFor(() => expect(arrow.getAttribute("aria-disabled")).toBeNull());
    expect(view.sent(controlWrite).at(-1)).toEqual({ control: "jog", axis, distance });
  }
});

test("a pending jog keeps keyboard focus and ignores another press", async () => {
  const pending = Promise.withResolvers<Response>();
  const view = mount(moving(), { [controlWrite]: () => pending.promise });
  const { panel } = await open(view);
  const jog = panel.getByRole("button", { name: "X plus" });
  const home = panel.getByRole("button", { name: "Home" });
  jog.focus();
  fireEvent.click(jog);
  await view.card.updateComplete;
  expect(jog.getAttribute("aria-disabled")).toBe("true");
  expect(home.getAttribute("aria-disabled")).toBe("true");
  expect(view.doc.activeElement === jog).toBe(true);
  fireEvent.click(home);
  fireEvent.click(jog);
  pending.resolve(status(204));
  await waitFor(() => expect(home.getAttribute("aria-disabled")).toBeNull());
  expect(view.sent(controlWrite)).toEqual([{ control: "jog", axis: "x", distance: 10 }]);
});

test("a cold nozzle locks E; the hot nozzle can retract and extrude in opposite directions", async () => {
  const view = mount(moving({ ...homed, steps: [1, 10] }), { [controlWrite]: () => status(204) });
  const { panel } = await open(view);
  const retract = panel.getByRole<HTMLButtonElement>("button", { name: "Retract" });
  const extrude = panel.getByRole<HTMLButtonElement>("button", { name: "Extrude" });
  expect(retract.disabled && extrude.disabled).toBe(true);
  expect(panel.queryByRole("button", { name: "50" })).toBeNull();
  expect(view.writes()).toEqual([]);
  view.card.printer = moving({ ...homed, can_extrude: true, steps: [1, 10] });
  await view.card.updateComplete;
  for (const button of [retract, extrude]) {
    expect(button.disabled).toBe(false);
    fireEvent.click(button);
    await view.card.updateComplete;
    await waitFor(() => expect(button.getAttribute("aria-disabled")).toBeNull());
  }
  expect(view.sent(controlWrite)).toEqual([
    { control: "jog", axis: "e", distance: -10 },
    { control: "jog", axis: "e", distance: 10 },
  ]);
});

test("a Move refusal appears in the panel; Escape closes it and returns focus to Move", async () => {
  const view = mount(moving(), {
    [controlWrite]: () => Response.json({ error: "out_of_range" }, { status: 422 }),
  });
  const { panel, trigger } = await open(view);
  const jog = panel.getByRole("button", { name: "Z down" });
  jog.focus();
  fireEvent.click(jog);
  expect((await panel.findByRole("alert")).getAttribute("data-error")).toBe("outOfBounds");
  fireEvent.keyDown(jog, { key: "Escape" });
  await view.card.updateComplete;
  expect(view.screen.queryByRole("dialog")).toBeNull();
  expect(view.doc.activeElement === trigger).toBe(true);
  fireEvent.click(trigger);
  await view.screen.findByRole("dialog");
  fireEvent.pointerDown(view.doc.body);
  await view.card.updateComplete;
  expect(view.screen.queryByRole("dialog")).toBeNull();
});

test("an open Move panel is hidden when Bambu switches to monitoring only", async () => {
  const current = bambu({ bambu_controls: "manual", details: { ...noDetails, motion: homed } });
  const view = mount(current);
  const { panel, trigger } = await open(view);
  const move = panel.getByRole("button", { name: "X plus" });
  view.card.printer = { ...current, bambu_controls: "monitoring_only" };
  fireEvent.click(move);
  await view.card.updateComplete;
  expect(view.screen.queryByRole("dialog")).toBeNull();
  expect(trigger).toHaveProperty("disabled", true);
  expect(view.writes()).toEqual([]);
});
