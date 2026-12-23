import { expect, jest, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import {
  bambu,
  member,
  mount,
  plug,
  plugWrite,
  powers,
  printer,
  readings,
  rebound,
  revision,
  settle,
  status,
} from "./fixture";

const name = "Plug power for U1";

test("multiple cards share one ingress-prefixed fleet power read and only show their own meters", async () => {
  const ingressPath = "/api/hassio_ingress/fixture";
  const request = `GET ${ingressPath}/api/home-assistant/power/readings`;
  const pending = Promise.withResolvers<Response>();
  const view = mount(
    printer({ status: "unavailable", light_on: true }),
    { [request]: () => pending.promise },
    { ingressPath },
  );
  const other = view.add(printer({ id: "2", name: "Other" }));
  await Promise.all([view.card.updateComplete, other.updateComplete]);
  pending.resolve(powers({ ...plug("on"), power: { state: "0", unit: "W" } }, plug("off", null, "2")));
  const power = await view.screen.findByRole("switch", { name, checked: true });
  const group = view.screen.getByRole("group", { name: "Device controls" });
  expect(group.contains(power)).toBe(true);
  expect(within(group).getByText("0 W")).toBeTruthy();
  expect(within(other).queryByRole("switch")).toBeNull();
  expect(within(other).getByRole("status").getAttribute("data-state")).toBe("off");
  expect(view.sent(request)).toHaveLength(1);
  expect(view.writes()).toEqual([]);
});

test("Members see measured power and their light but cannot switch the outlet", async () => {
  const view = mount(printer({ light_on: true }), { [readings]: () => powers(plug("on")) }, { session: member });
  const devices = within(await view.screen.findByRole("group", { name: "Device controls" }));
  const light = devices.getByRole("switch", { name: "Light on U1", checked: true });
  expect(light).toBeTruthy();
  expect(devices.queryByRole("switch", { name })).toBeNull();
  expect(await devices.findByText("9 W")).toBeTruthy();
  expect(view.writes()).toEqual([]);
});

test("an energy-only role creates no device group, and a standalone meter is read-only", async () => {
  const view = mount(printer(), {
    [readings]: () =>
      powers(
        { printer_id: "1", energy: { state: "1200", unit: "Wh" } },
        { printer_id: "2", power: { state: "12", unit: "W" } },
      ),
  });
  const other = view.add(printer({ id: "2" }));
  const group = await within(other).findByRole("group", { name: "Device controls" });
  expect(within(group).getByText("12 W")).toBeTruthy();
  expect(within(other).queryByRole("switch")).toBeNull();
  expect(view.screen.queryByRole("group", { name: "Device controls" })).toBeNull();
});

test.each(["printing", "paused"] as const)(
  "an on outlet can be cut while %s only after confirmation",
  async (job_state) => {
    const view = mount(bambu({ job_state, status: "unavailable" }), { [readings]: () => powers(plug("on")) });
    view.route(plugWrite, () => {
      view.route(readings, () => powers(plug("off")));
      return status(204);
    });
    const power = await view.screen.findByRole("switch", { name, checked: true });
    fireEvent.click(power);
    const dialog = await view.screen.findByRole("alertdialog", { name: "Turn off U1?" });
    const detail = view.doc.getElementById(dialog.getAttribute("aria-describedby") ?? "");
    expect(detail?.isConnected).toBe(true);
    expect(view.writes()).toEqual([]);
    fireEvent.click(within(dialog).getByRole("button", { name: "Turn power off" }));
    expect(await view.screen.findByRole("switch", { name, checked: false })).toBe(power);
    await waitFor(() => expect(view.doc.activeElement === power).toBe(true));
    expect(view.sent(plugWrite)).toEqual([{ state: "off", revision }]);
    expect(view.screen.queryByText("9 W")).toBeNull();
  },
);

test("Cancel restores focus to the switch without turning the plug off", async () => {
  const view = mount(printer(), { [readings]: () => powers(plug("on")) });
  const power = await view.screen.findByRole("switch", { name, checked: true });
  fireEvent.click(power);
  fireEvent.click(within(await view.screen.findByRole("alertdialog")).getByRole("button", { name: "Cancel" }));
  await view.card.updateComplete;
  expect(view.screen.queryByRole("alertdialog")).toBeNull();
  expect(view.doc.activeElement === power).toBe(true);
  expect(view.writes()).toEqual([]);
});

test("turning on sends once, stays unchecked while pending, and waits for a new reading after acknowledgement", async () => {
  const command = Promise.withResolvers<Response>();
  const readback = Promise.withResolvers<Response>();
  const view = mount(printer(), { [readings]: () => powers(plug("off")), [plugWrite]: () => command.promise });
  const power = await view.screen.findByRole("switch", { name, checked: false });
  fireEvent.click(power);
  fireEvent.click(power);
  expect(await view.screen.findByRole("switch", { name, checked: false, busy: true })).toBe(power);
  expect(power.getAttribute("aria-disabled")).toBe("true");
  expect(view.sent(plugWrite)).toEqual([{ state: "on", revision }]);
  view.route(readings, () => readback.promise);
  command.resolve(status(204));
  expect(await view.screen.findByRole("switch", { name, checked: false, busy: false })).toBe(power);
  readback.resolve(powers(plug("on")));
  expect(await view.screen.findByRole("switch", { name, checked: true })).toBe(power);
  expect(view.sent(readings)).toHaveLength(2);
});

test("a shared outlet refusal preserves the confirmed state and the command warning", async () => {
  const error =
    "This power switch is linked to more than one printer. It can show readings but cannot be controlled here.";
  const view = mount(printer(), {
    [readings]: () => powers(plug("off")),
    [plugWrite]: () => Response.json({ error }, { status: 409 }),
  });
  const power = await view.screen.findByRole("switch", { name, checked: false });
  fireEvent.click(power);
  expect(await view.screen.findByRole("alert")).toBeTruthy();
  expect(view.screen.getByRole("switch", { name, checked: false })).toBe(power);
  expect(view.sent(plugWrite)).toEqual([{ state: "on", revision }]);
});

test("a lost power-off command keeps the dialog busy until completion, then restores focus and requires reconfirmation", async () => {
  const pending = Promise.withResolvers<Response>();
  const view = mount(printer(), { [readings]: () => powers(plug("on")), [plugWrite]: () => pending.promise });
  const power = await view.screen.findByRole("switch", { name, checked: true });
  fireEvent.click(power);
  const dialog = within(await view.screen.findByRole("alertdialog"));
  fireEvent.click(dialog.getByRole("button", { name: "Turn power off" }));
  expect((await dialog.findByRole<HTMLButtonElement>("button", { name: "Turning off…" })).disabled).toBe(true);
  fireEvent.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(view.screen.getByRole("alertdialog")).toBeTruthy();
  pending.reject(new Error("lost response"));
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("powerUnconfirmed");
  expect(view.doc.activeElement === power).toBe(true);
  fireEvent.click(power);
  await view.screen.findByRole("alertdialog");
  expect(view.sent(plugWrite)).toEqual([{ state: "off", revision }]);
});

test("a failed refresh after a write keeps the command warning and makes the retained plug unavailable", async () => {
  const error = "Home Assistant did not confirm the command. Check the switch state before trying again.";
  const view = mount(printer(), { [readings]: () => powers(plug("off")) });
  view.route(plugWrite, () => {
    view.route(readings, () => status(503));
    return Response.json({ error }, { status: 503 });
  });
  fireEvent.click(await view.screen.findByRole("switch", { checked: false }));
  expect(await view.screen.findByRole("alert")).toBeTruthy();
  expect((await view.screen.findByRole("status")).getAttribute("data-state")).toBe("unavailable");
  expect(view.screen.queryByRole("switch")).toBeNull();
});

test("one shared poll survives the first card leaving, handles failure and detachment, then stops", async () => {
  jest.useFakeTimers();
  try {
    const view = mount(printer(), { [readings]: () => powers(plug("on"), plug("on", rebound, "2")) });
    const other = view.add(printer({ id: "2", name: "Other" }));
    await settle();
    expect(view.sent(readings)).toHaveLength(1);
    view.card.remove();
    view.route(readings, () => status(503));
    jest.advanceTimersByTime(10_000);
    await settle();
    expect(view.sent(readings)).toHaveLength(2);
    expect(within(other).getByRole("status").getAttribute("data-state")).toBe("unavailable");
    view.route(readings, () => powers());
    jest.advanceTimersByTime(10_000);
    await settle();
    expect(within(other).queryByRole("group", { name: "Device controls" })).toBeNull();
    other.remove();
    jest.advanceTimersByTime(20_000);
    await settle();
    expect(view.sent(readings)).toHaveLength(3);
    expect(view.writes()).toEqual([]);
  } finally {
    jest.useRealTimers();
  }
});

test.each([plug("off"), plug("on", rebound)])(
  "a changed reading invalidates an unsent power-off confirmation",
  async (next) => {
    jest.useFakeTimers();
    try {
      const view = mount(printer(), { [readings]: () => powers(plug("on")) });
      await settle();
      const power = view.screen.getByRole("switch", { name, checked: true });
      fireEvent.click(power);
      await view.card.updateComplete;
      expect(view.screen.getByRole("alertdialog")).toBeTruthy();
      view.route(readings, () => powers(next));
      jest.advanceTimersByTime(10_000);
      await settle();
      expect(view.screen.queryByRole("alertdialog")).toBeNull();
      expect(view.doc.activeElement === power).toBe(true);
      expect(view.writes()).toEqual([]);
    } finally {
      jest.useRealTimers();
    }
  },
);

test("a revised binding cannot submit a new command while the first is pending", async () => {
  jest.useFakeTimers();
  try {
    const pending = Promise.withResolvers<Response>();
    const view = mount(printer(), { [readings]: () => powers(plug("off")), [plugWrite]: () => pending.promise });
    await settle();
    const power = view.screen.getByRole("switch", { name, checked: false });
    fireEvent.click(power);
    view.route(readings, () => powers(plug("on", rebound)));
    jest.advanceTimersByTime(10_000);
    await settle();
    expect(view.screen.getByRole("switch", { name, checked: true, busy: true })).toBe(power);
    fireEvent.click(power);
    expect(view.screen.queryByRole("alertdialog")).toBeNull();
    expect(view.sent(plugWrite)).toEqual([{ state: "on", revision }]);
    pending.resolve(status(204));
    await settle();
    fireEvent.click(power);
    await view.card.updateComplete;
    fireEvent.click(within(view.screen.getByRole("alertdialog")).getByRole("button", { name: "Turn power off" }));
    await settle();
    expect(view.sent(plugWrite)).toEqual([
      { state: "on", revision },
      { state: "off", revision: rebound },
    ]);
  } finally {
    jest.useRealTimers();
  }
});

test("switch readback supersedes an older in-flight fleet poll", async () => {
  jest.useFakeTimers();
  try {
    const stale = Promise.withResolvers<Response>();
    const view = mount(printer(), { [readings]: () => powers(plug("off")) });
    await settle();
    const power = view.screen.getByRole("switch", { name, checked: false });
    let signal: AbortSignal | null | undefined;
    view.route(readings, (init) => {
      signal = init.signal;
      return stale.promise;
    });
    jest.advanceTimersByTime(10_000);
    await settle();
    expect(signal?.aborted).toBe(false);
    view.route(plugWrite, () => {
      view.route(readings, () => powers(plug("on")));
      return status(204);
    });
    fireEvent.click(power);
    await settle();
    expect(signal?.aborted).toBe(true);
    stale.resolve(powers(plug("off")));
    await settle();
    expect(view.screen.getByRole("switch", { name, checked: true })).toBe(power);
    expect(view.sent(plugWrite)).toEqual([{ state: "on", revision }]);
  } finally {
    jest.useRealTimers();
  }
});

test("signing out during a power write drops the old switch and never replays the command", async () => {
  const pending = Promise.withResolvers<Response>();
  const view = mount(printer(), { [readings]: () => powers(plug("off")), [plugWrite]: () => pending.promise });
  fireEvent.click(await view.screen.findByRole("switch", { name, checked: false }));
  await view.screen.findByRole("switch", { name, busy: true });
  view.runtime.setSession(null);
  pending.resolve(status(503));
  await view.card.updateComplete;
  await settle();
  expect(view.screen.queryByRole("switch")).toBeNull();
  expect(view.screen.queryByRole("alert")).toBeNull();
  expect(view.sent(plugWrite)).toEqual([{ state: "on", revision }]);
});
