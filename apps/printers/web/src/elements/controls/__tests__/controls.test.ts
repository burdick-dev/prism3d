import { expect, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { bambu, controlWrite, guest, member, mount, printer, removal, settle, status } from "./fixture";

test("Pause, Resume, and Stop follow reports rather than optimistic changes", async () => {
  const active = printer({ job_state: "printing", job_name: "bracket.gcode" });
  const view = mount(active, { [controlWrite]: () => status(204) });
  const pause = await view.screen.findByRole("button", { name: "Pause" });
  expect(view.writes()).toEqual([]);
  fireEvent.click(pause);
  await waitFor(() => expect(view.sent(controlWrite)).toEqual([{ control: "pause" }]));
  expect(view.screen.queryByRole("button", { name: "Resume" })).toBeNull();

  view.card.printer = { ...active, job_state: "paused" };
  fireEvent.click(await view.screen.findByRole("button", { name: "Resume" }));
  await waitFor(() => expect(view.sent(controlWrite)).toEqual([{ control: "pause" }, { control: "resume" }]));
  fireEvent.click(view.screen.getByRole("button", { name: "Stop" }));
  const dialog = within(await view.screen.findByRole("alertdialog", { name: "Stop the print on U1?" }));
  fireEvent.click(dialog.getByRole("button", { name: "Stop print" }));
  await waitFor(() => expect(view.sent(controlWrite).at(-1)).toEqual({ control: "stop" }));
  view.card.printer = { ...active, job_state: "cancelled" };
  await view.card.updateComplete;
  expect(view.screen.queryByRole("button", { name: "Stop" })).toBeNull();
  expect(view.screen.queryByRole("alertdialog")).toBeNull();
});

test("Stop starts on Keep printing, cancels with Escape and restores focus without a write", async () => {
  const view = mount(printer({ job_state: "printing", job_name: "bracket.gcode" }));
  const trigger = await view.screen.findByRole("button", { name: "Stop" });
  fireEvent.click(trigger);
  const dialog = await view.screen.findByRole("alertdialog");
  const keep = within(dialog).getByRole("button", { name: "Keep printing" });
  expect(view.doc.activeElement === keep).toBe(true);
  expect(view.doc.getElementById(dialog.getAttribute("aria-describedby") ?? "")?.isConnected).toBe(true);
  fireEvent(dialog, new Event("cancel", { cancelable: true }));
  await view.card.updateComplete;
  expect(view.screen.queryByRole("alertdialog")).toBeNull();
  expect(view.doc.activeElement === trigger).toBe(true);
  expect(view.writes()).toEqual([]);
});

test("a refused stop stays in the dialog and can be retried; its pending command is only sent once", async () => {
  const pending = Promise.withResolvers<Response>();
  const view = mount(printer({ job_state: "paused" }), { [controlWrite]: () => pending.promise });
  fireEvent.click(await view.screen.findByRole("button", { name: "Stop" }));
  const dialog = await view.screen.findByRole("alertdialog");
  const submit = within(dialog).getByRole("button", { name: "Stop print" });
  fireEvent.click(submit);
  fireEvent.click(submit);
  const busy = await within(dialog).findByRole<HTMLButtonElement>("button", { name: "Stopping…" });
  expect(busy.disabled).toBe(true);
  fireEvent(dialog, new Event("cancel", { cancelable: true }));
  expect(view.screen.getByRole("alertdialog") === dialog).toBe(true);
  pending.resolve(Response.json({ error: "refused" }, { status: 409 }));
  expect(await within(dialog).findByRole("alert")).toBeTruthy();
  expect(view.sent(controlWrite)).toEqual([{ control: "stop" }]);
  view.route(controlWrite, () => status(204));
  fireEvent.click(within(dialog).getByRole("button", { name: "Stop print" }));
  await waitFor(() => expect(view.screen.queryByRole("alertdialog")).toBeNull());
  expect(view.sent(controlWrite)).toHaveLength(2);
});

test("a replacement job cannot be stopped from a confirmation for the last job", async () => {
  const active = printer({ job_state: "printing", job_name: "bracket.gcode", job_started_at: 100 });
  const view = mount(active);
  fireEvent.click(await view.screen.findByRole("button", { name: "Stop" }));
  const submit = within(await view.screen.findByRole("alertdialog")).getByRole("button", { name: "Stop print" });
  view.card.printer = { ...active, job_started_at: 200 };
  fireEvent.click(submit);
  await view.card.updateComplete;
  expect(view.screen.queryByRole("alertdialog")).toBeNull();
  expect(view.writes()).toEqual([]);
});

test("a printer that does not answer shows its refusal on the card", async () => {
  const view = mount(printer({ job_state: "printing" }), { [controlWrite]: () => status(503) });
  fireEvent.click(await view.screen.findByRole("button", { name: "Pause" }));
  expect(await view.screen.findByRole("alert")).toBeTruthy();
  expect(view.screen.getByRole("button", { name: "Pause" })).toBeTruthy();
});

test("offline job controls stay visible, disabled, while the light is hidden", async () => {
  const view = mount(printer({ job_state: "printing", light_on: true, status: "unavailable" }));
  expect((await view.screen.findByRole<HTMLButtonElement>("button", { name: "Pause" })).disabled).toBe(true);
  expect(view.screen.getByRole<HTMLButtonElement>("button", { name: "Stop" }).disabled).toBe(true);
  expect(view.screen.queryByRole("switch", { name: "Light on U1" })).toBeNull();
  expect(view.writes()).toEqual([]);
});

test("monitoring-only Bambu keeps disabled controls and explicitly enabled Bambu sends manual commands", async () => {
  const monitored = bambu({ job_state: "paused", light_on: false });
  const view = mount(monitored, { [controlWrite]: () => status(204) });
  const resume = await view.screen.findByRole<HTMLButtonElement>("button", { name: "Resume" });
  expect(resume.disabled).toBe(true);
  expect(view.screen.getByRole<HTMLButtonElement>("switch", { name: "Light on U1" }).disabled).toBe(true);
  expect(view.writes()).toEqual([]);
  view.card.printer = { ...monitored, bambu_controls: "manual" };
  await view.card.updateComplete;
  expect(resume.disabled).toBe(false);
  fireEvent.click(resume);
  await waitFor(() => expect(view.sent(controlWrite)).toEqual([{ control: "resume", automatic: false }]));
});

test("Light hover describes the next state, sends nothing by itself, and Escape dismisses", async () => {
  const current = printer({ light_on: true });
  const view = mount(current, { [controlWrite]: () => status(204) });
  const light = await view.screen.findByRole("switch", { name: "Light on U1", checked: true });
  if (!light.parentElement) throw new Error("Missing tooltip anchor");
  fireEvent.pointerEnter(light.parentElement, { pointerType: "mouse" });
  const tip = await view.screen.findByRole("tooltip");
  expect(light.getAttribute("aria-describedby")).toBe(tip.id);
  expect(view.writes()).toEqual([]);
  fireEvent.keyDown(view.doc, { key: "Escape" });
  await view.card.updateComplete;
  expect(view.screen.queryByRole("tooltip")).toBeNull();
  fireEvent.pointerEnter(light.parentElement, { pointerType: "touch" });
  fireEvent.click(light);
  await waitFor(() => expect(view.sent(controlWrite)).toEqual([{ control: "light_off" }]));
  expect(light.getAttribute("aria-checked")).toBe("true");
  expect(view.screen.queryByRole("tooltip")).toBeNull();
  view.card.printer = { ...current, light_on: false };
  expect(await view.screen.findByRole("switch", { name: "Light on U1", checked: false })).toBe(light);
});

test("a Pause tooltip does not carry over to Resume after a status update", async () => {
  const active = printer({ job_state: "printing" });
  const view = mount(active);
  const pause = await view.screen.findByRole("button", { name: "Pause" });
  if (!pause.parentElement) throw new Error("Missing tooltip anchor");
  fireEvent.pointerEnter(pause.parentElement);
  const tooltip = await view.screen.findByRole("tooltip");
  expect(pause.getAttribute("aria-describedby")).toBe(tooltip.id);
  view.card.printer = { ...active, job_state: "paused" };
  await view.screen.findByRole("button", { name: "Resume" });
  expect(view.screen.queryByRole("tooltip")).toBeNull();
  expect(view.writes()).toEqual([]);
});

test("a focused icon reveals its tooltip; Escape hides it without moving focus or reopening on pointer leave", async () => {
  const view = mount(printer({ job_state: "printing" }));
  const pause = await view.screen.findByRole("button", { name: "Pause" });
  pause.focus();
  const tip = await view.screen.findByRole("tooltip");
  expect(pause.getAttribute("aria-describedby")).toBe(tip.id);
  fireEvent.keyDown(pause, { key: "Escape" });
  await view.card.updateComplete;
  expect(view.screen.queryByRole("tooltip")).toBeNull();
  expect(view.doc.activeElement === pause).toBe(true);
  if (!pause.parentElement) throw new Error("Missing tooltip anchor");
  fireEvent.pointerEnter(pause.parentElement, { pointerType: "mouse" });
  await view.screen.findByRole("tooltip");
  fireEvent.pointerLeave(pause.parentElement);
  await view.card.updateComplete;
  expect(view.screen.queryByRole("tooltip")).toBeNull();
  expect(view.writes()).toEqual([]);
});

test("read-only and guest cards offer no commands; an assigned idle member may use the light but not remove", async () => {
  const active = printer({ job_state: "printing", light_on: false });
  const guestView = mount(active, {}, { session: guest });
  const memberView = mount({ ...active, job_state: "standby" }, {}, { session: member });
  const restricted = memberView.add({ ...active, id: "2", job_state: "standby" }, false);
  await Promise.all([guestView.card.updateComplete, memberView.card.updateComplete, restricted.updateComplete]);
  expect(guestView.screen.queryByRole("button", { name: "Pause" })).toBeNull();
  expect(guestView.screen.queryByRole("switch")).toBeNull();
  expect(within(restricted).queryByRole("switch")).toBeNull();
  expect(memberView.screen.getByRole("switch", { name: "Light on U1" })).toBeTruthy();
  memberView.card.confirmRemove();
  await memberView.card.updateComplete;
  expect(memberView.screen.queryByRole("alertdialog")).toBeNull();
  expect(memberView.writes()).toEqual([]);
});

test("remove confirmation starts on Cancel, restores the supplied menu trigger, and keeps a refusal open", async () => {
  const view = mount(printer(), { [removal]: () => status(503) });
  await view.card.updateComplete;
  const menu = view.doc.createElement("button");
  menu.textContent = "Actions for U1";
  view.doc.body.prepend(menu);
  view.card.confirmRemove(menu);
  const dialog = await view.screen.findByRole("alertdialog", { name: "Remove U1?" });
  expect(view.doc.activeElement === within(dialog).getByRole("button", { name: "Cancel" })).toBe(true);
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  await view.card.updateComplete;
  expect(view.doc.activeElement === menu).toBe(true);
  expect(view.writes()).toEqual([]);
  view.card.confirmRemove(menu);
  const reopened = within(await view.screen.findByRole("alertdialog"));
  fireEvent.click(reopened.getByRole("button", { name: "Remove printer" }));
  expect((await reopened.findByRole("alert")).getAttribute("data-error")).toBe("failed");
  expect(view.sent(removal)).toHaveLength(1);
});

test("remove sends one delete while pending and closes when the service confirms", async () => {
  const pending = Promise.withResolvers<Response>();
  const view = mount(printer(), { [removal]: () => pending.promise });
  await view.card.updateComplete;
  view.card.confirmRemove();
  const dialog = within(await view.screen.findByRole("alertdialog"));
  const submit = dialog.getByRole("button", { name: "Remove printer" });
  fireEvent.click(submit);
  fireEvent.click(submit);
  expect((await dialog.findByRole<HTMLButtonElement>("button", { name: "Removing…" })).disabled).toBe(true);
  expect(view.sent(removal)).toHaveLength(1);
  pending.resolve(status(204));
  await waitFor(() => expect(view.screen.queryByRole("alertdialog")).toBeNull());
});

test("an unsent removal prompt cannot remove a replacement record", async () => {
  const view = mount(printer());
  await view.card.updateComplete;
  view.card.confirmRemove();
  const submit = within(await view.screen.findByRole("alertdialog")).getByRole("button", { name: "Remove printer" });
  view.card.printer = printer({ id: "2", name: "Replacement" });
  fireEvent.click(submit);
  await view.card.updateComplete;
  expect(view.screen.queryByRole("alertdialog")).toBeNull();
  expect(view.writes()).toEqual([]);
});

test("a pending command's notice cannot follow a session change into the current card", async () => {
  const pending = Promise.withResolvers<Response>();
  const view = mount(printer({ light_on: false }), { [controlWrite]: () => pending.promise });
  fireEvent.click(await view.screen.findByRole("switch", { checked: false }));
  await waitFor(() => expect(view.sent(controlWrite)).toHaveLength(1));
  view.runtime.setSession(guest);
  pending.resolve(status(503));
  await settle();
  expect(view.screen.queryByRole("alert")).toBeNull();
  expect(view.screen.queryByRole("switch")).toBeNull();
});
